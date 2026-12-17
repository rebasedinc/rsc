fn arm(value: Value) -> Pair {
    match value {
        Value::Groups => match GroupName::from_str(&text) {
            Ok(name) => Pair::Group(name),
            Err(error) => Pair::Arbitrary {
                key,
                value: error.to_string(),
            },
        },
        // The next two headers end at column 99.
        Value::DependencyGroupNamesWithALongName => match GroupName::from_str(&text_of_the_group) {
            Ok(name) => Pair::Group(name),
            Err(error) => Pair::Arbitrary {
                key,
                value: error.to_string(),
            },
        },
        Value::DependencyGroupNamesWithALongNamX => match GroupName::from_str(&text_of_the_group) {
            Ok(name) => Pair::Group(name),
            Err(error) => Pair::Arbitrary {
                key,
                value: error.to_string(),
            },
        },
        // The next two headers end at column 100. The comma after the arm needs one more column.
        Value::DependencyGroupNamesWithALongNameD => {
            match GroupName::from_str(&text_of_the_group) {
                Ok(name) => Pair::Group(name),
                Err(error) => Pair::Arbitrary {
                    key,
                    value: error.to_string(),
                },
            }
        }
        Value::DependencyGroupNamesWithALongNameX => {
            match GroupName::from_str(&text_of_the_group) {
                Ok(name) => Pair::Group(name),
                Err(error) => Pair::Arbitrary {
                    key,
                    value: error.to_string(),
                },
            }
        }
        // A tuple wider than 60 columns breaks in each position. The arm keeps its line.
        [first, second, third] => match (
            first.location.kind(),
            second.location.kind(),
            third.location.kind(),
        ) {
            (Kind::Fixed, Kind::Fixed, Kind::Memory) => Pair::Missing,
            _ => Pair::Group(name),
        },
        Value::Tuple => {
            match (
                first.location.kind(),
                second.location.kind(),
                third.location.kind_of_operand(),
            ) {
                (Kind::Fixed, Kind::Fixed, Kind::Memory) => Pair::Missing,
                _ => Pair::Group(name),
            }
        }
        Value::Chain => match self.groups.iter().find(|group| group.name == text) {
            Ok(name) => Pair::Group(name),
            Err(error) => Pair::Arbitrary {
                key,
                value: error.to_string(),
            },
        },
        Value::Commented => {
            // A comment keeps the block.
            match GroupName::from_str(&text) {
                Ok(name) => Pair::Group(name),
                Err(error) => Pair::Arbitrary {
                    key,
                    value: error.to_string(),
                },
            }
        }
    }
}
