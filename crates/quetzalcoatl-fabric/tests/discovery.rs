use quetzalcoatl_fabric::registry_witness::discovery::DirectWait;
use std::time::{Duration, Instant};

#[test]
fn failed_punches_remain_waiting_and_back_off_until_network_changes() {
    let mut wait = DirectWait::default();
    let mut now = Instant::now();
    for seconds in [1, 2, 4, 8, 16, 32, 60, 60] {
        assert!(wait.ready(now));
        wait.failed(now);
        assert!(!wait.ready(now));
        now += Duration::from_secs(seconds);
    }
    wait.network_changed();
    assert!(wait.ready(now));
    wait.failed(now);
    assert!(wait.ready(now + Duration::from_secs(1)));
}
