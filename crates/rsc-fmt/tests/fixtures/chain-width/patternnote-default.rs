fn f() {
    if let Some(ref /* key */ mut /* val */ state) = foo {
        go();
    }
    let foo @ /* foo */ bar(f) = 42;
}
