//! `wall-bridge.exe [--config <path>]`: the engine plus the status API.
//! A GUI-subsystem exe: it starts at logon of the operator's account and must not open a
//! console window on his desktop.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, RwLock};
    use tracing::{error, info};
    use wb_core::config::Config;
    use wb_core::health::State;
    use wb_core::status::{DisplayState, Status, TopologyState};

    const ROOT: &str = r"C:\ProgramData\WallBridge";

    if std::env::args().len() > 1 {
        attach_console();
    }
    let mut config_path = PathBuf::from(ROOT).join("config.toml");
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" => config_path = PathBuf::from(args.next().expect("--config <path>")),
            "--version" => {
                println!("{}", env!("CARGO_PKG_VERSION"));
                return;
            }
            // Diagnostics for tests on the real PC: print the Mosaic grids, or dissolve the
            // wall into separate displays (what the keeper's first restore step does).
            "--topology" => {
                let what = args.next().unwrap_or_default();
                let cfg = Config::load(&config_path).unwrap_or_default();
                std::process::exit(topology_cli(&what, &cfg));
            }
            // Puts the wall back on the desktop, as Windows sometimes does: for tests of the
            // keeper (e2e/snv/stall-test.ps1).
            "--wall-to-desktop" => {
                let cfg = Config::load(&config_path).unwrap_or_default();
                match wb_scanout::set_off_desktop(
                    |id| id.contains(&cfg.wall.monitor),
                    false,
                    |_| {},
                ) {
                    Ok(n) => println!("put on the desktop: {n:?}"),
                    Err(e) => {
                        eprintln!("{e:?}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            // The displays and senders as the preset page gets them (#40). Reads the card: a
            // running wall may miss a refresh.
            "--inventory" => {
                let cfg = Config::load(&config_path).unwrap_or_default();
                let file = PathBuf::from(ROOT).join("presets.json");
                let presets = wb_service::presets::PresetStore::open(file, &cfg).get();
                let seen = wb_service::inventory::read_displays(&cfg, &[]).unwrap_or_default();
                let senders = wb_service::inventory::read_senders(&cfg, &presets);
                let inv = wb_core::preset_edit::Inventory::from_seen(seen, senders, &cfg);
                println!("{}", serde_json::to_string_pretty(&inv).expect("json"));
                return;
            }
            other => {
                eprintln!("unknown argument {other}");
                std::process::exit(2);
            }
        }
    }

    let _log = match wb_service::logging::init(&PathBuf::from(ROOT).join("logs")) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("logging: {e}");
            std::process::exit(1);
        }
    };
    let cfg = match Config::load(&config_path) {
        Ok(c) => c,
        Err(e) => {
            error!(err = %e, "config");
            std::process::exit(1);
        }
    };
    info!(version = env!("CARGO_PKG_VERSION"), config = %config_path.display(), ?cfg, "wall-bridge starting");

    let _instance = match wb_service::instance::acquire() {
        Ok(Some(i)) => i,
        Ok(None) => {
            info!("another wall-bridge engine is running, exiting");
            return;
        }
        Err(e) => {
            error!(err = ?e, "single-instance mutex");
            std::process::exit(1);
        }
    };

    let presets = Arc::new(wb_service::presets::PresetStore::open(
        PathBuf::from(ROOT).join("presets.json"),
        &cfg,
    ));
    let requests = presets.connect_engine();
    // Without a presets file, and for the preset "SNV" made from the config, today's wall (#40).
    let (boot, boot_error) = wb_core::plan::boot_plan(&presets.get(), &cfg);
    if let Some(why) = &boot_error {
        error!(%why, "active preset cannot run on this PC");
    }

    let mut first = Status {
        version: env!("CARGO_PKG_VERSION").into(),
        state: State::Failed(vec![wb_core::health::Reason::DisplayNotAcquired]),
        uptime_s: 0,
        display: DisplayState {
            specialized: false,
            target_acquired: false,
            width: 0,
            height: 0,
            hz: 0.0,
        },
        // Unknown until the keeper's first read (a few ms after start).
        topology: TopologyState {
            matches: false,
            last_restore_ms: None,
            failures: 0,
            gave_up: false,
        },
        sender: wb_core::sender::SenderWatch::new(&cfg.sender.name).state(0),
        pacing: Default::default(),
        warnings: vec![],
        slow_shows: vec![],
        slow_shows_total: 0,
        preset: wb_core::status::PresetState {
            error: boot_error,
            ..Default::default()
        },
        outputs: vec![],
    };
    first.begin(&boot, false);
    let status = Arc::new(RwLock::new(first));

    if let Err(e) = wb_service::priority::raise_process() {
        error!(err = ?e, "could not raise the process to the High class");
    }

    // The displays are read here, before the keeper and the outputs touch them.
    let (dcfg, scfg, spresets) = (cfg.clone(), cfg.clone(), presets.clone());
    let inventory = wb_service::inventory::InventorySource::new(
        cfg.clone(),
        move |known| wb_service::inventory::read_displays(&dcfg, known),
        move || wb_service::inventory::read_senders(&scfg, &spresets.get()),
    );
    // The sockets of the card (#47). Their list takes up to 270 ms, so it is read here, once.
    let sockets = wb_topology::sockets::Sockets::load().and_then(|s| Ok((s.list()?, s)));
    let inventory = match sockets {
        Ok((ids, card)) => {
            info!(?ids, "display ids of the card");
            let inventory = Arc::new(inventory.with_sockets(&ids));
            let watched = inventory.clone();
            wb_service::priority::spawn_helper("sockets", move || {
                wb_service::inventory::watch_sockets(&watched, &card, &ids)
            })
            .expect("sockets thread");
            inventory
        }
        Err(e) => {
            error!(err = %e, "the card's sockets cannot be read, not tried again before the next start");
            Arc::new(inventory)
        }
    };
    let watched = inventory.clone();
    wb_service::priority::spawn_helper("displays", move || wb_service::inventory::watch(&watched))
        .expect("displays thread");

    let reacquire = Arc::new(wb_service::engine::Reacquire::default());
    let keep = Arc::new(std::sync::Mutex::new(boot.surround));
    if cfg.topology.enabled {
        let (kcfg, kstatus, kreacquire) = (cfg.clone(), status.clone(), reacquire.clone());
        let kkeep = keep.clone();
        wb_service::priority::spawn_helper("keeper", move || {
            wb_service::keeper::run(kcfg, kstatus, kreacquire, kkeep)
        })
        .expect("keeper thread");
    } else {
        info!("surround keeper disabled in config");
        status.write().expect("status lock").topology.matches = true;
    }

    let asked = wb_service::api::Asked::default();

    // Arena's crash folders, before BugSplat posts and deletes them at Arena's relaunch (#39).
    match wb_service::crash_keep::Paths::of_this_user(
        PathBuf::from(ROOT).join("crashes").join("arena"),
    ) {
        Some(paths) => {
            // After a crash the relaunched Arena gets back the scene that played (#39).
            if cfg.scene.reconnect {
                let files = wb_service::scene::Files {
                    memory: PathBuf::from(ROOT).join("scene.json"),
                    archive: paths.archive.clone(),
                    arena_log: paths.arena_log.clone(),
                };
                let (scfg, board) = (cfg.scene.clone(), asked.freeze.clone());
                wb_service::priority::spawn_helper("scene", move || {
                    let mut arena = wb_service::arena_proc::ArenaProc::default();
                    wb_service::scene::run(files, &scfg, move || arena.look(), board)
                })
                .expect("scene thread");
            } else {
                info!("scene reconnect disabled in config");
            }
            wb_service::priority::spawn_helper("crash-keep", move || {
                wb_service::crash_keep::run(paths)
            })
            .expect("crash-keep thread");
        }
        None => error!("no LOCALAPPDATA: arena crash folders are not kept"),
    }

    // The last hour of 10 s pacing windows for `/api/windows` (#36).
    let windows = Arc::new(RwLock::new(wb_core::window_log::WindowLog::new(
        wb_core::window_log::WINDOW_LOG_LEN,
    )));
    let api_windows = windows.clone();
    let arrivals = wb_service::api::SharedArrivals::default();
    let api_arrivals = arrivals.clone();
    let api_status = status.clone();
    let api_presets = presets.clone();
    let api_asked = asked.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let api_stop = stop.clone();
    let port = cfg.api.port;
    wb_service::priority::spawn_helper("api", move || {
        let rt = wb_service::priority::helper_runtime(2).expect("tokio runtime");
        rt.block_on(async move {
            let addr = std::net::SocketAddr::from(([0, 0, 0, 0], port));
            match tokio::net::TcpListener::bind(addr).await {
                Ok(l) => {
                    info!(%addr, "status api listening");
                    let app = wb_service::api::router(
                        api_status,
                        api_windows,
                        api_arrivals,
                        api_presets,
                        inventory,
                        api_asked,
                        api_stop,
                    )
                    .into_make_service_with_connect_info::<std::net::SocketAddr>();
                    if let Err(e) = axum::serve(l, app).await {
                        error!(err = ?e, "status api stopped");
                    }
                }
                Err(e) => error!(%addr, err = ?e, "status api bind failed"),
            }
        });
    })
    .expect("api thread");

    // The outputs run on their own threads; this one only watches them.
    wb_service::priority::helper_thread();
    let engine = wb_service::supervisor::Engine {
        cfg,
        status,
        windows,
        arrivals,
        reacquire,
        stop,
        keep,
        presets,
        taken: Arc::new(wb_service::taken::Taken::open(
            PathBuf::from(ROOT).join("taken-displays.json"),
        )),
        numbers: asked.numbers,
        freeze: asked.freeze,
        requests,
    };
    match engine.run(boot) {
        Ok(()) => {
            info!("engine stopped gracefully, exiting");
            std::process::exit(0);
        }
        Err(e) => {
            error!(err = %e, "engine failed");
            std::process::exit(1);
        }
    }
}

#[cfg(windows)]
fn topology_cli(what: &str, cfg: &wb_core::config::Config) -> i32 {
    use wb_topology::{Nvapi, RawGrid, PINNED};
    let nv = match Nvapi::load() {
        Ok(n) => n,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let read = match nv.read_raw() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let grids: Vec<_> = read.iter().map(RawGrid::to_grid).collect();
    println!("driver {:?}", nv.driver_version());
    for g in &grids {
        println!(
            "grid {}x{} {}x{}@{} ids {:x?}",
            g.rows, g.cols, g.width, g.height, g.freq, g.ids
        );
    }
    let def = cfg.topology.wall_def();
    println!("matches definition: {}", def.matches(&grids));
    match what {
        "read" => 0,
        "separate" => {
            let pinned = RawGrid::from_bytes(PINNED).expect("pinned grid");
            let want = def.separate_grids(&grids);
            let raw: Vec<RawGrid> = want
                .iter()
                .map(|g| {
                    read.iter()
                        .find(|r| {
                            g.ids.len() == 1
                                && def.keep_single.contains(&g.ids[0])
                                && r.to_grid() == *g
                        })
                        .copied()
                        .unwrap_or_else(|| RawGrid::from_grid(g, &pinned))
                })
                .collect();
            match nv.set_raw(&raw) {
                Ok(()) => {
                    println!("separated into {} grids", raw.len());
                    0
                }
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            }
        }
        other => {
            eprintln!("--topology read|separate, got '{other}'");
            2
        }
    }
}

/// CLI output (`--version`, `--topology`) from a GUI-subsystem exe: a redirected stdout
/// (PowerShell capture, a pipe) already works; started from a console, print into it.
#[cfg(windows)]
fn attach_console() {
    use windows::Win32::System::Console::{
        AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
    };
    let redirected =
        unsafe { GetStdHandle(STD_OUTPUT_HANDLE) }.is_ok_and(|h| !h.is_invalid() && !h.0.is_null());
    if !redirected {
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("wall-bridge runs on Windows only");
    std::process::exit(1);
}
