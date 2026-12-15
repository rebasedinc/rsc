fn f0() {
    cfg_select! {
        all(any(target_os = "linux", target_os = "android"), target_arch = "vvvvv") => {
            run();
        }
        _ => {
            stop();
        }
    }
}
fn f1() {
    cfg_select! {
        all(
            any(target_os = "linux", target_os = "android"),
            target_arch = "vvvvvv"
        ) => {
            run();
        }
        _ => {
            stop();
        }
    }
}
fn f2() {
    cfg_select! {
        any(
            unix,
            all(
                test,
                vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv
            )
        ) => {
            run();
        }
        _ => {
            stop();
        }
    }
}
fn f3() {
    if guard {
        if guard {
            cfg_select! {
                all(feature = "vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv") => {
                    run();
                }
                _ => {
                    stop();
                }
            }
        }
    }
}
