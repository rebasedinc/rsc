mod m {
    struct Registry {
        all_names: Vec<&'static str>, // So we can return a static slice.
        deprecated_aliases: HashMap<&'static str, &'static str>, // deprecated name -> preferred name
        deprecation_messages: HashMap<&'static str, &'static str>, // action name -> deprecation message
        documentation: HashMap<&'static str, &'static str>,        // action name -> documentation
    }
}
