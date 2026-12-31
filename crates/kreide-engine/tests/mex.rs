// SPDX-License-Identifier: MPL-2.0
use kreide_engine::*;
use std::time::{Duration, Instant};

const SOURCE: &str = r#"#include "mex.h"
void mexFunction(int nl, mxArray *l[], int nr, const mxArray *r[]) {
  if (nr != 1) mexErrMsgIdAndTxt("t:n", "one input");
  l[0] = mxCreateDoubleScalar(2 * mxGetScalar(r[0]));
}
"#;

/// Compiles a MEX file, which takes its mx functions from this program, and calls it.
#[test]
fn compile_and_call() {
    let dir = std::env::temp_dir().join(format!("kreide-mex-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("twice.c"), SOURCE).unwrap();
    let engine = Eigenkleid::start(&dir, || {});
    engine.eval("mex twice.c");
    engine.eval("x = twice(21); try, twice(); catch e, m = e.message; end");
    let (mut done, mut errors, mut values) = (0, String::new(), vec![]);
    let begin = Instant::now();
    while done < 2 {
        match engine.poll() {
            Some(Event::Done(_)) => done += 1,
            Some(Event::Output { text, error: true }) => errors += &text,
            Some(Event::Workspace(w)) => values = w.into_iter().map(|v| v.preview).collect(),
            _ => std::thread::sleep(Duration::from_millis(1)),
        }
        assert!(begin.elapsed() < Duration::from_secs(20), "no answer");
    }
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(errors, "");
    assert!(values.contains(&"42".to_owned()) && values.contains(&"one input".to_owned()), "{values:?}");
}
