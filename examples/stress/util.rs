#[derive(Clone, Copy, Debug)]
pub(crate) struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    pub(crate) fn next_usize(&mut self, upper: usize) -> usize {
        if upper == 0 {
            return 0;
        }

        (self.next_u64() as usize) % upper
    }

    pub(crate) fn next_f32(&mut self, min: f32, max: f32) -> f32 {
        let unit = (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32;
        min + (max - min) * unit
    }

    pub(crate) fn shuffle<T>(&mut self, values: &mut [T]) {
        if values.len() < 2 {
            return;
        }

        for index in (1..values.len()).rev() {
            let swap = self.next_usize(index + 1);
            values.swap(index, swap);
        }
    }
}
