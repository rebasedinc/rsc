fn f() {
    match x {
        Some(None) | Some(A) | Some(B) | Some(C) | Some(D) | Some(E) | Some(F) | Some(G)
        | Some(H) | Some(I) | Some(J) => true,
        _ => false,
    }
}
