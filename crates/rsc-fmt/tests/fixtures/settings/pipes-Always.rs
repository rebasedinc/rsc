fn f() {
    match x {
        // one
        | A => 1,
        | B | C if d => 2,
        #[e] /* two */ | D => 3,
        /* three */ | E => 4,
        | _ => 5,
    }
}
