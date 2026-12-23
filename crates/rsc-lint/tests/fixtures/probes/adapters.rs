//! Iterator adapters: the item type and the later use of an iterator decide the report.
#![warn(clippy::by_ref_peekable_peek, clippy::cloned_instead_of_copied, clippy::filter_map_bool_then)]
#![warn(clippy::flat_map_option, clippy::format_collect, clippy::inspect_for_each, clippy::into_iter_on_ref)]
#![warn(clippy::iter_on_empty_collections, clippy::iter_on_single_items, clippy::iter_out_of_bounds)]
#![warn(clippy::iter_overeager_cloned, clippy::manual_repeat_n, clippy::manual_str_repeat)]
#![warn(clippy::manual_try_fold, clippy::map_all_any_identity, clippy::map_collect_result_unit)]
#![warn(clippy::map_with_unused_argument_over_ranges, clippy::naive_bytecount, clippy::needless_collect)]
#![warn(clippy::range_zip_with_len, clippy::redundant_iter_cloned, clippy::suspicious_map)]
#![warn(clippy::unnecessary_filter_map, clippy::unnecessary_find_map)]
#![allow(unused)]
fn see(n: u32) {}
fn adapters(a: &[u32], bytes: &[u8], words: &[String], mut it: impl Iterator<Item = u32>, n: usize) {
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
    let _ = a.iter().fold(Some(0u32), |sum, x| sum?.checked_add(*x));
    let _ = a.iter().map(|_| Ok::<(), u8>(())).collect::<Result<(), _>>();
    let _ = a.iter().map(|x| Ok::<u32, u8>(*x)).collect::<Result<Vec<_>, _>>();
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
fn pairs(a: &[u32]) {
    let _ = [1, 2, 3].iter().skip(4);
    let _ = [1, 2, 3].iter().skip(2);
    let _ = a.iter().zip(0..a.len());
}
