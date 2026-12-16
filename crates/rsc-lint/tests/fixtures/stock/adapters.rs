#![allow(unused)]
use std::collections::HashMap;
fn see(n: u32) {}
fn adapters(a: &[u32], bytes: &[u8], words: &[String], m: &HashMap<u32, u32>, mut it: impl Iterator<Item = u32>, n: usize) {
    let _ = it.by_ref().peekable().peek();
    let _ = it.by_ref().take(2);
    let _ = a.into_iter();
    let _ = a.iter();
    let _ = a.iter().cloned();
    let _ = a.iter().copied();
    let _ = words.iter().cloned().count();
    let _ = words.iter().cloned().take(2);
    let _ = words.iter().take(2).cloned();
    let _ = a.iter().filter_map(|x| (*x != 0).then(|| x + 1));
    let _ = a.iter().flat_map(|x| x.checked_add(1));
    let _ = a.iter().filter_map(|x| x.checked_add(1));
    let _ = a.iter().filter_map(|x| Some(x + 1));
    let _ = a.iter().find_map(|x| Some(x + 1));
    let _ = a.iter().filter(|x| **x != 0).map(|x| x + 1);
    let _ = a.iter().filter_map(|x| if *x != 0 { Some(x + 1) } else { None });
    let _ = a.iter().map(|x| format!("{x}")).collect::<String>();
    let _ = a.iter().map(|x| x + 1).count();
    let _ = a.iter().map(|x| x + 1).collect::<Vec<_>>().len();
    let _ = a.iter().map(|x| *x > 0).all(|x| x);
    let _ = a.iter().map(|x| *x > 0).any(|x| !x);
    let _ = a.iter().fold(0, |sum, x| sum + x);
    let _ = a.iter().fold(Some(0u32), |sum, x| sum?.checked_add(*x));
    let _ = a.iter().fold(2, |v, x| v + x);
    let _ = a.iter().map(|_| Ok::<(), u8>(())).collect::<Result<(), _>>();
    let _ = a.iter().map(|x| Ok::<u32, u8>(*x)).collect::<Result<Vec<_>, _>>();
    let _ = m.iter().map(|(_, v)| v);
    let _ = m.values();
    let _ = (0..a.len()).zip(a.iter());
    let _ = a.iter().enumerate();
    let _ = (0..n).map(|_| 1);
    let _ = (0..n).map(|i| i + 1);
    let _ = std::iter::repeat(4).take(n);
    let _ = std::iter::repeat("ab").take(n).collect::<String>();
    let _ = [7u8].into_iter();
    let _ = [7u8, 8].into_iter();
    let _: Option<u32> = [].into_iter().next();
    let _ = [1, 2].iter().nth(3);
    let _ = [1, 2].iter().nth(1);
    let _ = bytes.iter().filter(|x| **x == 65).count();
    let _ = bytes.iter().filter(|x| **x != 65).count();
    it.inspect(|x| see(*x)).for_each(|_| ());
}
fn flatten(options: Vec<Option<u8>>, results: Vec<Result<u8, u8>>) {
    let _ = options.into_iter().filter(|x| x.is_some()).map(|x| x.unwrap());
    let _ = results.into_iter().filter(|x| x.is_ok()).map(|x| x.unwrap());
}
fn find(a: &[Option<u32>]) {
    let _ = a.iter().find(|x| x.is_some()).map(|x| x.unwrap());
    let _ = a.iter().filter(|x| x.is_some()).map(|x| x.unwrap());
}
fn convert(n: u32) -> Option<u32> { n.checked_add(3) }
fn pairs(a: &[u32]) {
    let _ = [1, 2, 3].iter().skip(4);
    let _ = [1, 2, 3].iter().skip(2);
    let _ = a.iter().zip(0..a.len());
    let _ = (0..8).filter(|n| convert(*n).is_some()).map(|x| convert(x).unwrap());
}
