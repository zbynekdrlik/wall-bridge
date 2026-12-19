use wb_core::miss_diag::{join_labels, Miss, PollSteps, ReportTime, SlowPoll};

// 2026-11-13T02:02:05.372Z
const AT: u64 = 1_794_535_325_372;

#[test]
fn a_slow_poll_names_its_start_offset_outcome_and_every_step() {
    let p = SlowPoll {
        at_ms: AT,
        offset_us: 10_412,
        total_us: 9_993,
        outcome: "new",
        steps: PollSteps {
            lock_us: 1,
            boxes_us: 2,
            boxes_flush_us: 3,
            map_us: 4,
            copy_us: 5,
            copy_flush_us: 9_978,
        },
    };
    assert_eq!(
        p.label(),
        "02:02:05.372/+10412/9993/new/l1,b2,bf3,m4,c5,cf9978"
    );
}

#[test]
fn a_miss_after_the_window_report_carries_the_report_and_its_lock_wait() {
    let m = Miss {
        at_ms: AT,
        missed: 1,
        dt_us: 33_340,
        wait_at_us: 17_102,
        report: Some(ReportTime {
            total_us: 2_950,
            status_lock_us: 2_610,
        }),
    };
    assert_eq!(
        m.label(),
        "02:02:05.372/1/dt33340/wait_at17102/report2950,lock2610"
    );
}

#[test]
fn a_miss_with_no_report_before_it_says_so() {
    let m = Miss {
        at_ms: AT,
        missed: 2,
        dt_us: 50_001,
        wait_at_us: 14_300,
        report: None,
    };
    assert_eq!(m.label(), "02:02:05.372/2/dt50001/wait_at14300/report-");
}

#[test]
fn labels_join_with_commas_and_none_is_empty() {
    let m = |ms: u64| Miss {
        at_ms: ms,
        missed: 1,
        dt_us: 33_000,
        wait_at_us: 14_000,
        report: None,
    };
    assert_eq!(join_labels(&[] as &[Miss], Miss::label), "");
    assert_eq!(
        join_labels(&[m(0), m(1_500)], Miss::label),
        "00:00:00.000/1/dt33000/wait_at14000/report-,00:00:01.500/1/dt33000/wait_at14000/report-"
    );
}
