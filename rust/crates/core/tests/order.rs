//! The order of jobs: what a job needs comes before it, and few pictures wait.
use aureliano_core::pipeline::order;

/// The most pictures there are at a time, without the photo.
fn most(inputs: &[Vec<usize>], list: &[usize]) -> usize {
    let mut here: Vec<usize> = vec![];
    let mut most = 0;
    for (at, job) in list.iter().enumerate() {
        assert!(inputs[*job].iter().all(|j| here.contains(j)), "{job} comes too early: {list:?}");
        here.push(*job);
        most = most.max(here.len());
        here.retain(|j| list[at + 1..].iter().any(|n| inputs[*n].contains(j)));
    }
    most
}

#[test]
fn few_pictures_wait() {
    // Eight blends of nine pictures. In a row from either side, three are enough.
    for swapped in [false, true] {
        for backwards in [false, true] {
            let mut inputs = vec![vec![]; 9];
            for n in 0..8 {
                let other = if backwards { 7 - n } else { n + 1 };
                let last = if n > 0 {
                    8 + n
                } else if backwards {
                    8
                } else {
                    0
                };
                inputs.push(if swapped { vec![other, last] } else { vec![last, other] });
            }
            let list = order(&inputs, 16);
            assert_eq!(list.len(), 17);
            assert_eq!(most(&inputs, &list), 3, "{list:?}");
        }
    }
    // As a tree: two, two of those, and so on.
    let tree: Vec<Vec<usize>> = (0..15).map(|n| if n < 8 { vec![] } else { vec![(n - 8) * 2, (n - 8) * 2 + 1] }).collect();
    assert_eq!(most(&tree, &order(&tree, 14)), 5);
}

#[test]
fn paths_that_double_take_no_time() {
    let inputs: Vec<Vec<usize>> = (0usize..60).map(|n| (n.saturating_sub(2)..n).collect()).collect();
    let list = order(&inputs, 59);
    assert_eq!(list.len(), 60);
    assert_eq!(most(&inputs, &list), 3);
}
