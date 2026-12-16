fn measure() {
    if ready {
        if ready {
            let neg = || {
                Box::new(OptimizedExpr::NegPred(Box::new(OptimizedExpr::Ident(
                    "e".to_owned(),
                ))))
            };
            let pos = || {
                Box::new(OptimizedExpr::PosPred(Box::new(OptimizedExpr::Ident(
                    "e".to_owned(),
                ))))
            };
            let small = || Box::new(OptimizedExpr::PosPred(Box::new(val())));
        }
    }
}
