fn example() {
    if ready {
        if ready {
            if ready {
                if ready {
                    let response =
                        match rpc_call(this.connection.clone(), session_id.clone(), directories)
                            .await
                        {
                            Ok(x) => x,
                            Err(e) => return Err(e),
                        };
                }
            }
        }
    }
}
