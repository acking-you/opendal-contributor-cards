/// A small seeded generator: FNV-1a over the seed's characters, then
/// mulberry32. Not for anything but drawing.
#[derive(Debug, Clone)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: &str) -> Self {
        let mut a: u32 = 0x811c_9dc5;
        for ch in seed.chars() {
            a = (a ^ u32::from(ch)).wrapping_mul(0x0100_0193);
        }
        Self(a)
    }

    /// The next number in `[0, 1)`.
    pub fn next_f64(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_javascript_generator() {
        // the JavaScript cards' rng("terrain/xuanwo"), run in node
        let mut r = Rng::new("terrain/xuanwo");
        let first: Vec<f64> = (0..3).map(|_| r.next_f64()).collect();
        assert_eq!(
            first,
            vec![0.13208359479904175, 0.6786904754117131, 0.6867307457141578]
        );
        assert_ne!(Rng::new("terrain/tison").next_f64(), first[0]);
    }
}
