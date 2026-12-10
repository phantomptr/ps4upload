//! The helper's stop, in a process of its own (it ends the one helper a process has).
#![cfg(unix)]

use std::time::{Duration, Instant};

use ps4upload_ava1::gen;
use ps4upload_ctest::{count, eventually, ffi, helper, text, Count, Trust};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_waits_for_the_launch_it_is_in_the_middle_of() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    // Signed in and answering before the stop begins.
    text(&c, gen::METHOD_HW_TEMPS, json!({})).await.unwrap();
    unsafe { ffi::ctest_set_launch_delay_ms(2500) };
    let launch = tokio::spawn(async move {
        let _ = text(&c, gen::METHOD_APP_LAUNCH, json!({"title_id": "CUSA12345"})).await;
    });
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(count(Count::Launches), 0, "still inside the console's call");
    let started = Instant::now();
    tokio::task::spawn_blocking(|| unsafe { ffi::ctest_helper_stop(200) })
        .await
        .unwrap();
    assert_eq!(
        count(Count::Launches),
        1,
        "the stop returned after {:?}, in the middle of the launch",
        started.elapsed()
    );
    let _ = eventually(5, || launch.is_finished()).await;
}
