/// Numbers that look random and are the same in every run, from the xorshift generator of a seed.
#[derive(Debug, Clone)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        // The generator never leaves zero.
        Dice(if seed == 0 { 1 } else { seed })
    }

    /// The next number below `n`, zero for `n` zero.
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % (n.max(1) as u64)).unwrap_or(0)
    }

    /// One of `items`.
    #[track_caller]
    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        let at = self.below(items.len());
        *items.get(at).unwrap_or_else(|| panic!("nothing to pick from"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_gives_the_same_numbers_in_every_run_and_all_below_the_bound() {
        for seed in [0, 1, u64::MAX] {
            let (mut one, mut two) = (Dice::new(seed), Dice::new(seed));
            let rolled: Vec<usize> = (0..200).map(|_| one.below(6)).collect();
            assert_eq!(rolled, (0..200).map(|_| two.below(6)).collect::<Vec<_>>());
            for side in 0..6 {
                assert!(rolled.contains(&side), "seed {seed} never gives {side}");
            }
            assert!(rolled.iter().all(|&side| side < 6));
            assert_eq!(one.below(0), 0);
        }
    }

    #[test]
    fn a_pick_is_one_of_the_items() {
        let mut dice = Dice::new(7);
        let picked: Vec<&str> = (0..50).map(|_| dice.pick(&["a", "b"])).collect();
        assert!(picked.contains(&"a") && picked.contains(&"b"));
    }
}
