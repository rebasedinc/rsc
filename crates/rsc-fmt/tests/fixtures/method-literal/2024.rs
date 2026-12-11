fn setup() {
    let short = Callback {
        system_id: commands.register_system(|query: Query<&Callback>| {
            let n_callbacks = query.iter().len();
            println!("This is a short message.");
        }),
    };
    let ordinary=Callback{system_id:commands.register_system(|query:Query<&Callback>|{let n_callbacks=query.iter().len();println!("This is the ordinary callback system. There are currently {n_callbacks} callbacks in the world.");}),};
    let next = 0;
}
fn controls() {
    let val = R {
        field: obj.method(|| {
            let a = 0;
            println!(
                "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
            );
        }),
    };
    let val=R{field:obj.method(||{let a=0;println!("xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx");}),};
    let val = R {
        field: free_function(|| {
            let a = 0;
            println!(
                "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
            );
        }),
    };
    let tail = 77;
}
