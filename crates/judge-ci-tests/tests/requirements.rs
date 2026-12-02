#[cfg(not(verus_keep_ghost))]
use chrono_judge_ci::codec;
#[cfg(not(verus_keep_ghost))]
use chrono_judge_ci::requirements::query;
#[cfg(not(verus_keep_ghost))]
use std::path::Path;

#[cfg(not(verus_keep_ghost))]
#[test]
fn scoped_query_rejects_an_outside_profile_before_reading_it() {
    let request =
        br#"{"operation":"schedule","profile":"../outside","candidate":"abc","initial":true}"#;
    assert!(
        query(Path::new("."), request)
            .unwrap_err()
            .contains("invalid relative path")
    );
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn full_schedule_requires_a_base_and_rejects_scoped_fields() {
    for request in [
        br#"{"operation":"full-schedule","profile":"p","candidate":"c"}"#.as_slice(),
        br#"{"operation":"full-schedule","profile":"p","candidate":"c","base":"b","initial":true}"#,
    ] {
        let error = query(Path::new("."), request).unwrap_err();
        assert!(
            error.contains("missing field") || error.contains("unknown field"),
            "{error}"
        );
    }
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn collection_only_accepts_a_manifest_under_the_declared_state_root() {
    let request = br#"{"operation":"collect","profile":"profile.json","manifest":"README.md","candidate":"x","initial":true}"#;
    assert!(
        query(Path::new("."), request)
            .unwrap_err()
            .contains("must reside")
    );
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn unit_query_rejects_profile_and_unit_drift_before_reading_the_original() {
    use serde_json::json;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let report = ".chrono-harness/state/a/check.json";
    let digest = "5399ca3f602934d92f370ad3a154782e0bc126daa02ce7dabc6426cdd2c60438";
    let request = |profile_sha256: &str, unit: &str, path: &str| {
        let input = json!({"operation":"unit-originals", "profile":"unit-profile.json",
            "profile_sha256":profile_sha256, "unit":unit,
            "report":{"path":path,"sha256":"deliberately-wrong"},
            "transport":{"source_directory":".chrono-harness/state/a/","directory":".chrono-harness/state/download/"}});
        query(&root, &serde_json::to_vec(&input).unwrap()).unwrap_err()
    };
    assert_eq!(
        request("changed", "unit-a", report),
        "collection check profile changed"
    );
    assert_eq!(
        request("changed", "other", "wrong"),
        "collection check profile changed"
    );
    assert_eq!(
        request(digest, "other", report),
        "unit report differs from profile registration"
    );
    assert_eq!(
        request(digest, "unit-a", "wrong"),
        "unit report differs from profile registration"
    );
}

#[cfg(not(verus_keep_ghost))]
#[allow(dead_code)]
#[path = "../../judge-ci/src/scheduling_git.rs"]
mod scheduling_git;

#[cfg(not(verus_keep_ghost))]
#[test]
fn scheduling_reads_fixed_snapshots_and_preserves_the_first_git_error() {
    use serde_json::{Value, json};
    let response = |value: Value| format!("{}\n", json!({"Ok":value}));
    let before = response(json!({"effective_path":"before","values":{"before":{"v":1}}}));
    let after = response(json!({"effective_path":"after","values":{"after":{"v":2}}}));
    let setup = [
        response(json!({"bound":true})),
        response(Value::Null),
        response(json!("tree-a")),
        response(json!("tree-b")),
    ]
    .concat();
    let observation = json!({"processes":[{"argv":["git","show"]}]});
    let frames = [
        setup.clone(),
        before.clone(),
        after,
        response(Value::Null),
        response(observation.clone()),
    ]
    .concat();
    let mut sent = Vec::new();
    let pair = scheduling_git::collect(&mut sent, frames.as_bytes(), "policy", "a", "b").unwrap();
    assert_eq!(pair.previous.values["before"]["v"], 1);
    assert_eq!(pair.candidate.effective_path, "after");
    assert_eq!(pair.candidate.values["after"]["v"], 2);
    assert_eq!(pair.observation, observation);
    let operations = String::from_utf8(sent)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        json!(operations),
        json!([
            {"mode":"config","config":"policy","base":"a","candidate":"b"},
            {"op":"verify-config","candidate":"b"},{"op":"verify-tree","endpoint":"base"},
            {"op":"verify-tree","endpoint":"candidate"},{"op":"registry-snapshot","endpoint":"base"},
            {"op":"registry-snapshot","endpoint":"candidate"},{"op":"verify-config","candidate":"b"},{"op":"observation"}
        ])
    );
    let mut sent = Vec::new();
    let refused = format!("{setup}{before}{{\"Err\":\"missing registry\"}}\n");
    let error = scheduling_git::collect(&mut sent, refused.as_bytes(), "policy", "a", "b")
        .err()
        .unwrap();
    assert_eq!(error, "missing registry");
    assert_eq!(String::from_utf8(sent).unwrap().lines().count(), 6);
    for bad in [
        frames.trim_end().to_owned(),
        format!("{frames}extra"),
        frames.replace(&response(observation), &response(Value::Null)),
    ] {
        assert!(scheduling_git::collect(Vec::new(), bad.as_bytes(), "policy", "a", "b").is_err());
    }
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn scoped_filemap_selects_direct_or_registered_sources_at_its_own_endpoint() {
    use scheduling_git::{Snapshot, scoped_filemap};
    use serde_json::json;
    use std::collections::BTreeMap;

    let path = "custom/index.json";
    let part = "custom/project.json";
    let root = json!({"fragments":[part],"files":[]});
    let row = json!({"path":"site/index.html"});
    let projected = json!({"files":[row]});
    let sources = BTreeMap::from([
        (path.to_owned(), root.clone()),
        (part.to_owned(), json!({"files":[row]})),
    ]);

    let snapshot: Snapshot = serde_json::from_value(json!({
        "effective_path":"host.json", "values":{
            "host.json":{"registries":{"filemap":path}},
            (path):root, (part):sources[part]
        }
    }))
    .unwrap();
    assert_eq!(
        scoped_filemap(
            path,
            Some(&snapshot),
            || panic!("reread cached root"),
            || panic!("reread cached fragment"),
            |documents| {
                assert_eq!(documents, &snapshot.values);
                Ok(projected.clone())
            }
        )
        .unwrap(),
        projected
    );

    let custom = "site/filemap.json";
    let direct = BTreeMap::from([
        (custom.to_owned(), root.clone()),
        (part.to_owned(), sources[part].clone()),
    ]);
    assert_eq!(
        scoped_filemap(
            custom,
            Some(&snapshot),
            || Ok(root.clone()),
            || Ok(direct.clone()),
            |documents| {
                assert_eq!(documents, &direct);
                Ok(projected.clone())
            }
        )
        .unwrap(),
        projected
    );

    let single = json!({"files":[{"path":"base-only"}]});
    assert_eq!(
        scoped_filemap(
            path,
            None,
            || Ok(single.clone()),
            || panic!("old runner has no filemap-at operation"),
            |_| panic!("single file must not request projection")
        )
        .unwrap(),
        single
    );
    assert_eq!(
        scoped_filemap(
            path,
            None,
            || Ok(root.clone()),
            || Err("missing fixed-commit fragment".into()),
            |_| panic!("incomplete sources must not be projected")
        )
        .unwrap_err(),
        "missing fixed-commit fragment"
    );
    assert_eq!(
        scoped_filemap(
            path,
            None,
            || Ok(root),
            || Ok(sources),
            |_| Err("duplicate registration".into())
        )
        .unwrap_err(),
        "duplicate registration"
    );
}

#[cfg(not(verus_keep_ghost))]
use chrono_judge_ci::originals;
#[cfg(not(verus_keep_ghost))]
#[path = "../../judge-ci/src/runtime_session/originals.rs"]
mod collector_reader;

#[cfg(not(verus_keep_ghost))]
#[test]
fn collector_sends_raw_original_only_after_size_admission() {
    use serde_json::{Value, json};
    let operation = json!({"operation":"restore-scoped-process","limit":3});
    let path = ".chrono-harness/state/out";
    let read = json!({"read_original":{"path":path,"sha256":"retained"}});
    let bytes = [0, 0xff, b'\n'];
    let input = format!("{read}\n{{\"send_original\":true}}\n{{\"Ok\":\"restored\"}}\n");
    let mut output = Vec::new();
    let mut supply = |original: &originals::Original| {
        assert_eq!(original.path, path);
        assert_eq!(original.sha256, "retained");
        Ok(bytes.to_vec())
    };
    let result: String =
        collector_reader::transfer(&mut input.as_bytes(), &mut output, &operation, &mut supply)
            .unwrap();
    assert_eq!(result, "restored");
    let header = format!("{operation}\n{{\"Ok\":3}}\n");
    assert_eq!(output, [header.as_bytes(), &bytes].concat());
    for (reply, message) in [
        (r#"{"Err":"over budget"}"#, "over budget"),
        (
            r#"{"Ok":"early success"}"#,
            "invalid original length acknowledgement",
        ),
        (
            r#"{"send_original":false}"#,
            "invalid original length acknowledgement",
        ),
        ("", "incomplete runner response"),
    ] {
        let input = format!(
            "{read}\n{reply}{}",
            if reply.is_empty() { "" } else { "\n" }
        );
        let mut output = Vec::new();
        let error = collector_reader::transfer::<Value>(
            &mut input.as_bytes(),
            &mut output,
            &operation,
            &mut supply,
        )
        .unwrap_err();
        assert!(error.contains(message), "{error}");
        assert_eq!(output, header.as_bytes());
    }
    let input = format!("{read}\n{{\"Err\":\"reader error\"}}\n");
    let mut output = Vec::new();
    let error = collector_reader::transfer::<Value>(
        &mut input.as_bytes(),
        &mut output,
        &operation,
        &mut |_| Err("reader error".into()),
    )
    .unwrap_err();
    assert_eq!(error, "reader error");
    assert_eq!(
        output,
        format!("{operation}\n{{\"Err\":\"reader error\"}}\n").as_bytes()
    );
}

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
verus! {
pub fn fragmented_filemap_preserves_the_projection_and_inline_value() {
    use super::policy::git_terminal::effective_filemap;
    use crate::expect;
    let refuse = || -> (value: Result<u64, String>)
        ensures match value { Err(e) => e@ == "missing fragment"@, Ok(_) => false }
    { Err("missing fragment".to_string()) };
    expect(matches!(effective_filemap(12u64, false, refuse), Ok(12u64)));
    match effective_filemap(12u64, true, refuse) {
        Err(e) => expect(super::policy::verified_text::equal_text(e.as_str(), "missing fragment")),
        Ok(_) => expect(false),
    }
    let project = || -> (value: Result<u64, String>) ensures value == Ok::<u64,String>(23) { Ok(23) };
    expect(matches!(effective_filemap(12u64, true, project), Ok(23u64)));
}

pub fn original_frames_accept_one_complete_line(bytes: &[u8])
{
    let complete = super::policy::session_frame::complete_line(bytes);
    if bytes.len() == 0 { assert(!complete); }
    else {
        let terminal = bytes[bytes.len()-1];
        assert(complete == (terminal == 10u8));
    }
}
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn local_files_match_exactly_and_only_directories_can_hold_reports() {
    let policy: chrono_judge_ci::Policy = serde_json::from_value(serde_json::json!({
        "artifacts": [".chrono-harness/pr.json", ".chrono-harness/state/"],
        "filemap": "files.json", "projects": "projects.json", "required_inputs": [],
        "operation_timeout_seconds": 1, "operation_output_limit_bytes": 1024
    }))
    .unwrap();
    for (path, declared, report_directory) in [
        (".chrono-harness/pr.json", true, false),
        (".chrono-harness/pr.json.bak", false, false),
        (".chrono-harness/pr.json/child", false, false),
        (".chrono-harness/state/report", true, true),
        (".chrono-harness/state-old/report", false, false),
    ] {
        assert_eq!(policy.is_declared_artifact(path), declared, "{path}");
        assert_eq!(
            policy.in_artifact_directory(path),
            report_directory,
            "{path}"
        );
    }
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn book_skill_directory_and_guide_alias_use_the_fixed_git_tree() {
    use std::collections::BTreeMap;
    let tree = BTreeMap::from([
        (
            ".claude/skills".to_string(),
            ("120000".to_string(), String::new()),
        ),
        (
            "CLAUDE.md".to_string(),
            ("100644".to_string(), String::new()),
        ),
        (
            "skills/publish/SKILL.md".to_string(),
            ("100644".to_string(), String::new()),
        ),
    ]);
    assert!(chrono_judge_ci::check_tree_alias(&tree, ".claude/skills", "../skills").is_ok());
    assert!(chrono_judge_ci::check_tree_alias(&tree, "AGENTS.md", "CLAUDE.md").is_ok());
    for target in [
        "../../skills",
        "../skill",
        "../.claude",
        "../missing",
        "../",
    ] {
        assert!(
            chrono_judge_ci::check_tree_alias(&tree, ".claude/skills", target).is_err(),
            "{target}"
        );
    }
}
