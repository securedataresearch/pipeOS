//! What is written where anybody may pick it up, such as a backup on a
//! drive (#243): closed with a key, in pieces, so that it is never held
//! whole and a piece that was changed, left out or moved is noticed.
//!
//! The key is worked out from words a person keeps on paper, by the same
//! slow function as a password (`password.rs`). Each thing that is sealed
//! has a key of its own under it, from 16 random bytes kept beside it, so
//! the count of pieces can start at nothing each time. AES-256-GCM, which
//! a future computer halves and does not break.

use std::num::NonZeroU32;

use aws_lc_rs::{aead, hmac, pbkdf2, rand};

use crate::Failed;

/// As for a password.
#[cfg(not(test))]
const ROUNDS: u32 = 600_000;
#[cfg(test)]
const ROUNDS: u32 = 1_000;

/// How much a sealed piece is longer than what is in it.
pub const LONGER: usize = 16;

/// The key everything of one box is sealed under.
pub struct Key([u8; 32]);

impl Key {
    /// The key that these words and this salt give. It takes a moment, on
    /// purpose.
    #[must_use]
    pub fn from_words(words: &str, salt: &[u8; 16]) -> Self {
        let mut made = [0; 32];
        let rounds = NonZeroU32::new(ROUNDS).unwrap_or(NonZeroU32::MIN);
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA512, rounds, salt, words.as_bytes(), &mut made);
        Self(made)
    }

    /// A key that was kept.
    #[must_use]
    pub fn kept(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The key, to keep where only root reads.
    #[must_use]
    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// What only someone with the key could have written under `text`.
    #[must_use]
    pub fn mark(&self, text: &[u8]) -> [u8; 32] {
        let mut out = [0; 32];
        let key = hmac::Key::new(hmac::HMAC_SHA256, &self.0);
        out.copy_from_slice(hmac::sign(&key, &[b"pipeOS mark\n", text].concat()).as_ref());
        out
    }
}

/// Sixteen random bytes: a salt, or what one sealed thing is told apart by.
///
/// # Errors
///
/// When the system gives no random numbers.
pub fn random() -> Result<[u8; 16], Failed> {
    let mut made = [0; 16];
    rand::fill(&mut made).map_err(|_| Failed("get random numbers"))?;
    Ok(made)
}

/// Seals the pieces of one thing, or opens them, in their order.
pub struct Pieces {
    key: aead::LessSafeKey,
    next: u64,
}

impl Pieces {
    /// For the thing told apart by `which`.
    ///
    /// # Errors
    ///
    /// When the library refuses the key.
    pub fn of(key: &Key, which: &[u8; 16]) -> Result<Self, Failed> {
        let under = hmac::Key::new(hmac::HMAC_SHA256, &key.0);
        let own = hmac::sign(&under, &[b"pipeOS pieces\n".as_slice(), which].concat());
        let key = aead::UnboundKey::new(&aead::AES_256_GCM, own.as_ref()).map_err(|_| Failed("make a key"))?;
        Ok(Self {
            key: aead::LessSafeKey::new(key),
            next: 0,
        })
    }

    /// Where in the order this piece is, and whether it is the last: both
    /// are sealed with it.
    fn place(&mut self, last: bool) -> (aead::Nonce, aead::Aad<[u8; 1]>) {
        let mut nonce = [0; aead::NONCE_LEN];
        nonce[4..].copy_from_slice(&self.next.to_be_bytes());
        self.next += 1;
        (
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from([u8::from(last)]),
        )
    }

    /// Seals the next piece where it is, which makes it [`LONGER`].
    ///
    /// # Errors
    ///
    /// When the library fails.
    pub fn seal(&mut self, piece: &mut Vec<u8>, last: bool) -> Result<(), Failed> {
        let (nonce, aad) = self.place(last);
        self.key
            .seal_in_place_append_tag(nonce, aad, piece)
            .map_err(|_| Failed("seal a piece"))
    }

    /// Opens the next piece where it is.
    ///
    /// # Errors
    ///
    /// When it is not the piece that was sealed in this place with this key.
    pub fn open(&mut self, piece: &mut Vec<u8>, last: bool) -> Result<(), Failed> {
        let (nonce, aad) = self.place(last);
        let length = self
            .key
            .open_in_place(nonce, aad, piece)
            .map_err(|_| Failed("open a piece: it is not what was sealed"))?
            .len();
        piece.truncate(length);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_open_only_in_their_order_with_their_key() {
        let key = Key::from_words("otter-12 plum-07", &[1; 16]);
        let sealed = |last| {
            let mut pieces = Pieces::of(&key, &[2; 16]).unwrap();
            let (mut a, mut b) = (b"first".to_vec(), b"second".to_vec());
            pieces.seal(&mut a, false).unwrap();
            pieces.seal(&mut b, last).unwrap();
            (a, b)
        };
        let (mut a, mut b) = sealed(true);
        assert_eq!(a.len(), 5 + LONGER);
        let mut opening = Pieces::of(&key, &[2; 16]).unwrap();
        opening.open(&mut a, false).unwrap();
        opening.open(&mut b, true).unwrap();
        assert_eq!(
            (a.as_slice(), b.as_slice()),
            (b"first".as_slice(), b"second".as_slice())
        );

        let (a, b) = sealed(true);
        let other = Key::from_words("otter-12 plum-08", &[1; 16]);
        // another key, another thing, the second piece first, and an end
        // that was not the end
        for (key, which, mut piece, last) in [
            (&other, [2; 16], a.clone(), false),
            (&key, [3; 16], a.clone(), false),
            (&key, [2; 16], b.clone(), false),
            (&key, [2; 16], a.clone(), true),
        ] {
            assert!(Pieces::of(key, &which).unwrap().open(&mut piece, last).is_err());
        }
        assert_ne!(key.mark(b"x"), other.mark(b"x"));
    }
}
