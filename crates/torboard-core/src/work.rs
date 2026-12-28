//! The cost of posting: an Equi-X puzzle that is slow to solve and quick to
//! check. A solution counts only if its hash falls under a target, so `effort`
//! is the average number of solutions someone has to find.

use crate::{Error, Result, id::hash};
use equix::{EquiXBuilder, SolverMemory};
use std::sync::atomic::{AtomicBool, Ordering};

/// Solutions one ordinary processor core finds in a second. Measured with
/// `cargo run --release --example puzzle -p torboard-core`.
pub const EFFORT_PER_SECOND: u64 = 300;

const NONCE: usize = 8;
const SOLUTION: usize = 16;

fn challenge(subject: &[u8], nonce: &[u8]) -> [u8; 32] {
    hash("torboard/1/work", &[subject, nonce].concat())
}

fn meets(challenge: &[u8; 32], solution: &[u8], effort: u64) -> bool {
    let h = hash("torboard/1/effort", &[challenge, solution].concat());
    let value = u64::from_be_bytes(h[..8].try_into().expect("8 bytes"));
    u128::from(value) * u128::from(effort) <= u128::from(u64::MAX)
}

/// Solves the puzzle, or returns `None` once `cancel` is set.
pub fn solve(subject: &[u8], effort: u64, cancel: &AtomicBool) -> Option<String> {
    if effort == 0 {
        return Some(String::new());
    }
    let builder = EquiXBuilder::new();
    let mut memory = SolverMemory::new();
    let mut start = [0u8; NONCE];
    getrandom::fill(&mut start).expect("the operating system provides randomness");
    let mut nonce = u64::from_le_bytes(start);
    while !cancel.load(Ordering::Relaxed) {
        nonce = nonce.wrapping_add(1);
        let bytes = nonce.to_le_bytes();
        let challenge = challenge(subject, &bytes);
        // About one challenge in a hundred has no usable program. Try the next.
        let Ok(puzzle) = builder.build(&challenge) else { continue };
        for solution in puzzle.solve_with_memory(&mut memory) {
            let solution = solution.to_bytes();
            if meets(&challenge, &solution, effort) {
                return Some(hex::encode([&bytes[..], &solution[..]].concat()));
            }
        }
    }
    None
}

pub fn verify(subject: &[u8], work: &str, effort: u64) -> Result<()> {
    if effort == 0 {
        return if work.is_empty() { Ok(()) } else { Err(Error::Work) };
    }
    let mut bytes = [0u8; NONCE + SOLUTION];
    hex::decode_to_slice(work, &mut bytes).map_err(|_| Error::Work)?;
    let (nonce, solution) = bytes.split_at(NONCE);
    let challenge = challenge(subject, nonce);
    if !meets(&challenge, solution, effort) {
        return Err(Error::Work);
    }
    let solution = solution.try_into().expect("16 bytes");
    EquiXBuilder::new().verify_bytes(&challenge, solution).map_err(|_| Error::Work)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_solution_fits_only_its_own_subject() {
        let go = AtomicBool::new(false);
        let work = solve(b"post one", 4, &go).unwrap();
        verify(b"post one", &work, 4).unwrap();
        assert!(verify(b"post two", &work, 4).is_err());
        assert!(verify(b"post one", &work, u64::MAX).is_err());
        assert!(verify(b"post one", "", 4).is_err());
    }

    #[test]
    fn solving_can_be_cancelled() {
        assert_eq!(solve(b"x", u64::MAX, &AtomicBool::new(true)), None);
    }
}
