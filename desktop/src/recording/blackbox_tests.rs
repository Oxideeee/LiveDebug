use super::*;
use crate::{recording::streaming_tests::wait_for, stream::Stream};

#[test]
fn disconnect_clears_fault_and_latch() {
    let mut rec = Recording::default();
    rec.blackbox.fault = json!({"target":"previous"});
    rec.blackbox.last = Some(1.);
    rec.disconnect_in_place();
    assert!(rec.blackbox.fault.is_null());
    assert!(rec.blackbox.last.is_none());
}

#[test]
fn latch_is_opt_in_persistent_and_read_only() {
    let dir = std::env::temp_dir().join(format!(
        "ld-bb-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut r = Recording::streaming(
        vec!["x".into()],
        Stream::spawn(|t| Ok(vec![if t < 0.05 { 0. } else { 1. }])),
    );
    r.blackbox.directory = Some(dir.clone());
    let command = |r: &mut Recording, q: Value| -> Value {
        serde_json::from_str(&r.blackbox_command(&q.to_string())).unwrap()
    };
    assert_eq!(command(&mut r, json!({"action":"list"}))["enabled"], false);
    assert!(!dir.exists());
    r.configure_scope(&json!({"trigger":{"mode":"single","kind":"rise","source":"x","level":0.5,"pre":0.04,"post":0.04}}).to_string(),"[]").unwrap();
    assert_eq!(command(&mut r, json!({"action":"enable"}))["enabled"], true);
    command(&mut r, json!({"action":"context","fault":{"pc":"0x100"}}));
    r.breaks.push_back((0.03, 3));
    wait_for(&mut r, |r| r.end > 0.12);
    for _ in 0..200 {
        if !list(&dir).unwrap().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let result = command(&mut r, json!({"action":"disable"}));
    assert_eq!(result["enabled"], false);
    assert_eq!(result["items"].as_array().unwrap().len(), 1, "{result}");
    assert_eq!(r.scope.hits.len(), 1);
    let id = &result["items"][0]["id"];
    let capture = &command(&mut r, json!({"action":"get","id":id}))["capture"];
    assert_eq!(capture["context"]["trigger"]["source"], "x");
    assert_eq!(capture["context"]["fault"]["pc"], "0x100");
    assert_eq!(capture["gaps"][0][1], 3);
    assert!(capture["channels"][0]["fft"]["mags"].is_array());
    let times = capture["times"].as_array().unwrap();
    let hit = r.scope.hits[0];
    assert!(
        times[0].as_f64().unwrap() >= hit - 0.04
            && times.last().unwrap().as_f64().unwrap() <= hit + 0.04
    );
    let dest = dir.join("output");
    let export = json!({"action":"export","id":id,"path":dest});
    assert_eq!(command(&mut r, export.clone())["ok"], true);
    assert_eq!(command(&mut r, export)["ok"], false);
    assert_eq!(
        &serde_json::from_slice::<Value>(&fs::read(dest).unwrap()).unwrap(),
        capture
    );
    assert_eq!(
        command(&mut r, json!({"action":"get","id":"../bad"}))["ok"],
        false
    );
    fs::remove_dir_all(dir).unwrap();
}
