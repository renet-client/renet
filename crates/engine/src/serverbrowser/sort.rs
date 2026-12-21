//! `std::stable_sort` and `std::sort` as implemented by libstdc++ 13 (the
//! standard library DDNet's Linux builds use).
//!
//! The server browser's comparators are not strict weak orderings (the
//! "players and ping" one is not transitive), so the result depends on the
//! exact sequence of comparisons and moves. Rust's sorts would order such
//! lists differently, so the libstdc++ algorithms are reproduced here.

/// `std::stable_sort(first, last, comp)` (merge sort with a temporary
/// buffer of `(n + 1) / 2` elements, chunks of 7 insertion-sorted).
pub fn stable_sort<T: Clone>(v: &mut [T], comp: &mut dyn FnMut(&T, &T) -> bool) {
    let n = v.len();
    if n == 0 {
        return;
    }
    let half = n.div_ceil(2);
    let mut buffer: Vec<T> = v[..half].to_vec();
    stable_sort_adaptive(v, half, &mut buffer, comp);
}

fn stable_sort_adaptive<T: Clone>(
    v: &mut [T],
    middle: usize,
    buffer: &mut [T],
    comp: &mut dyn FnMut(&T, &T) -> bool,
) {
    merge_sort_with_buffer(&mut v[..middle], buffer, comp);
    merge_sort_with_buffer(&mut v[middle..], buffer, comp);
    let len1 = middle;
    let len2 = v.len() - middle;
    merge_adaptive(v, middle, len1, len2, buffer, comp);
}

const CHUNK_SIZE: usize = 7;

fn merge_sort_with_buffer<T: Clone>(
    v: &mut [T],
    buffer: &mut [T],
    comp: &mut dyn FnMut(&T, &T) -> bool,
) {
    let len = v.len();
    let mut step = CHUNK_SIZE;
    chunk_insertion_sort(v, step, comp);
    while step < len {
        merge_sort_loop(v, &mut buffer[..len], step, comp);
        step *= 2;
        merge_sort_loop(&buffer[..len], v, step, comp);
        step *= 2;
    }
}

fn chunk_insertion_sort<T: Clone>(v: &mut [T], chunk: usize, comp: &mut dyn FnMut(&T, &T) -> bool) {
    let mut first = 0;
    while v.len() - first >= chunk {
        insertion_sort(&mut v[first..first + chunk], comp);
        first += chunk;
    }
    insertion_sort(&mut v[first..], comp);
}

fn merge_sort_loop<T: Clone>(
    src: &[T],
    dst: &mut [T],
    step: usize,
    comp: &mut dyn FnMut(&T, &T) -> bool,
) {
    let two_step = 2 * step;
    let mut first = 0;
    let mut result = 0;
    let last = src.len();
    while last - first >= two_step {
        result = move_merge(
            &src[first..first + step],
            &src[first + step..first + two_step],
            dst,
            result,
            comp,
        );
        first += two_step;
    }
    let step = (last - first).min(step);
    move_merge(
        &src[first..first + step],
        &src[first + step..last],
        dst,
        result,
        comp,
    );
}

/// `__move_merge`: merges `a` and `b` into `dst[result..]`, `b` first on
/// `comp(b, a)`.
fn move_merge<T: Clone>(
    a: &[T],
    b: &[T],
    dst: &mut [T],
    mut result: usize,
    comp: &mut dyn FnMut(&T, &T) -> bool,
) -> usize {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if comp(&b[j], &a[i]) {
            dst[result] = b[j].clone();
            j += 1;
        } else {
            dst[result] = a[i].clone();
            i += 1;
        }
        result += 1;
    }
    for x in &a[i..] {
        dst[result] = x.clone();
        result += 1;
    }
    for x in &b[j..] {
        dst[result] = x.clone();
        result += 1;
    }
    result
}

fn merge_adaptive<T: Clone>(
    v: &mut [T],
    middle: usize,
    len1: usize,
    len2: usize,
    buffer: &mut [T],
    comp: &mut dyn FnMut(&T, &T) -> bool,
) {
    if len1 <= len2 {
        // __move_merge_adaptive(buffer, buffer_end, middle, last, first)
        buffer[..len1].clone_from_slice(&v[..middle]);
        let (mut b1, e1) = (0usize, len1);
        let (mut f2, l2) = (middle, v.len());
        let mut result = 0;
        while b1 != e1 && f2 != l2 {
            if comp(&v[f2], &buffer[b1]) {
                v[result] = v[f2].clone();
                f2 += 1;
            } else {
                v[result] = buffer[b1].clone();
                b1 += 1;
            }
            result += 1;
        }
        while b1 != e1 {
            v[result] = buffer[b1].clone();
            b1 += 1;
            result += 1;
        }
    } else {
        // __move_merge_adaptive_backward(first, middle, buffer, buffer_end, last)
        buffer[..len2].clone_from_slice(&v[middle..]);
        let first1 = 0usize;
        let mut last1 = middle;
        let first2 = 0usize;
        let mut last2 = len2;
        let mut result = v.len();
        if first1 == last1 {
            for k in (first2..last2).rev() {
                result -= 1;
                v[result] = buffer[k].clone();
            }
            return;
        } else if first2 == last2 {
            return;
        }
        last1 -= 1;
        last2 -= 1;
        loop {
            if comp(&buffer[last2], &v[last1]) {
                result -= 1;
                v[result] = v[last1].clone();
                if first1 == last1 {
                    for k in (first2..=last2).rev() {
                        result -= 1;
                        v[result] = buffer[k].clone();
                    }
                    return;
                }
                last1 -= 1;
            } else {
                result -= 1;
                v[result] = buffer[last2].clone();
                if first2 == last2 {
                    return;
                }
                last2 -= 1;
            }
        }
    }
}

/// `__insertion_sort`.
fn insertion_sort<T: Clone>(v: &mut [T], comp: &mut dyn FnMut(&T, &T) -> bool) {
    if v.is_empty() {
        return;
    }
    for i in 1..v.len() {
        if comp(&v[i], &v[0]) {
            let val = v[i].clone();
            for k in (0..i).rev() {
                v[k + 1] = v[k].clone();
            }
            v[0] = val;
        } else {
            unguarded_linear_insert(v, i, comp);
        }
    }
}

/// `__unguarded_linear_insert`.
fn unguarded_linear_insert<T: Clone>(
    v: &mut [T],
    mut last: usize,
    comp: &mut dyn FnMut(&T, &T) -> bool,
) {
    let val = v[last].clone();
    let mut next = last - 1;
    while comp(&val, &v[next]) {
        v[last] = v[next].clone();
        last = next;
        next = next.wrapping_sub(1);
    }
    v[last] = val;
}

const THRESHOLD: usize = 16;

/// `std::sort(first, last, comp)` (introsort: median-of-three quicksort,
/// heap sort past `2 * log2(n)` levels, final insertion sort).
pub fn sort<T: Clone>(v: &mut [T], comp: &mut dyn FnMut(&T, &T) -> bool) {
    let n = v.len();
    if n == 0 {
        return;
    }
    let lg = (usize::BITS - 1 - n.leading_zeros()) as usize;
    introsort_loop(v, 0, n, lg * 2, comp);
    final_insertion_sort(v, comp);
}

fn introsort_loop<T: Clone>(
    v: &mut [T],
    first: usize,
    mut last: usize,
    mut depth: usize,
    comp: &mut dyn FnMut(&T, &T) -> bool,
) {
    while last - first > THRESHOLD {
        if depth == 0 {
            partial_sort(&mut v[first..last], comp);
            return;
        }
        depth -= 1;
        let cut = unguarded_partition_pivot(v, first, last, comp);
        introsort_loop(v, cut, last, depth, comp);
        last = cut;
    }
}

fn move_median_to_first<T: Clone>(
    v: &mut [T],
    result: usize,
    a: usize,
    b: usize,
    c: usize,
    comp: &mut dyn FnMut(&T, &T) -> bool,
) {
    if comp(&v[a], &v[b]) {
        if comp(&v[b], &v[c]) {
            v.swap(result, b);
        } else if comp(&v[a], &v[c]) {
            v.swap(result, c);
        } else {
            v.swap(result, a);
        }
    } else if comp(&v[a], &v[c]) {
        v.swap(result, a);
    } else if comp(&v[b], &v[c]) {
        v.swap(result, c);
    } else {
        v.swap(result, b);
    }
}

fn unguarded_partition_pivot<T: Clone>(
    v: &mut [T],
    first: usize,
    last: usize,
    comp: &mut dyn FnMut(&T, &T) -> bool,
) -> usize {
    let mid = first + (last - first) / 2;
    move_median_to_first(v, first, first + 1, mid, last - 1, comp);
    // __unguarded_partition(first + 1, last, first)
    let pivot = first;
    let mut f = first + 1;
    let mut l = last;
    loop {
        while comp(&v[f], &v[pivot]) {
            f += 1;
        }
        l -= 1;
        while comp(&v[pivot], &v[l]) {
            l -= 1;
        }
        if f >= l {
            return f;
        }
        v.swap(f, l);
        f += 1;
    }
}

fn final_insertion_sort<T: Clone>(v: &mut [T], comp: &mut dyn FnMut(&T, &T) -> bool) {
    if v.len() > THRESHOLD {
        insertion_sort(&mut v[..THRESHOLD], comp);
        for i in THRESHOLD..v.len() {
            unguarded_linear_insert(v, i, comp);
        }
    } else {
        insertion_sort(v, comp);
    }
}

/// `__partial_sort(first, last, last)`: heap sort.
fn partial_sort<T: Clone>(v: &mut [T], comp: &mut dyn FnMut(&T, &T) -> bool) {
    make_heap(v, comp);
    let mut last = v.len();
    while last > 1 {
        last -= 1;
        // __pop_heap(first, last, last)
        let value = v[last].clone();
        v[last] = v[0].clone();
        adjust_heap(&mut v[..last], 0, last, value, comp);
    }
}

fn make_heap<T: Clone>(v: &mut [T], comp: &mut dyn FnMut(&T, &T) -> bool) {
    let len = v.len();
    if len < 2 {
        return;
    }
    let mut parent = (len - 2) / 2;
    loop {
        let value = v[parent].clone();
        adjust_heap(v, parent, len, value, comp);
        if parent == 0 {
            return;
        }
        parent -= 1;
    }
}

fn adjust_heap<T: Clone>(
    v: &mut [T],
    mut hole: usize,
    len: usize,
    value: T,
    comp: &mut dyn FnMut(&T, &T) -> bool,
) {
    let top = hole;
    let mut second = hole;
    while second < (len - 1) / 2 {
        second = 2 * (second + 1);
        if comp(&v[second], &v[second - 1]) {
            second -= 1;
        }
        v[hole] = v[second].clone();
        hole = second;
    }
    if len & 1 == 0 && second == (len - 2) / 2 {
        second = 2 * (second + 1);
        v[hole] = v[second - 1].clone();
        hole = second - 1;
    }
    // __push_heap
    let mut parent = hole.wrapping_sub(1) / 2;
    while hole > top && comp(&v[parent], &value) {
        v[hole] = v[parent].clone();
        hole = parent;
        parent = hole.wrapping_sub(1) / 2;
    }
    v[hole] = value;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts() {
        let mut x: Vec<i32> = (0..200).map(|i| (i * 7919) % 101).collect();
        let mut y = x.clone();
        sort(&mut x, &mut |a, b| a < b);
        stable_sort(&mut y, &mut |a, b| a < b);
        let mut z = x.clone();
        z.sort();
        assert_eq!(x, z);
        assert_eq!(y, z);
    }
}
