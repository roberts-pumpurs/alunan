pub use crate::adr_0051_error_cleanup::Timing;
use crate::{
    data::{LocalId, Op, Span},
    diagnostic::{Error, Result},
};

#[derive(Clone)]
pub struct Release {
    pub timing: Timing,
    pub buffer: LocalId,
    pub allocator: LocalId,
    pub span: Span,
}

impl Release {
    pub fn operation(&self) -> Op {
        Op::Free {
            buffer: self.buffer,
            allocator: self.allocator,
        }
    }

    pub fn check(&self, pending: &[Self]) -> Result<()> {
        if let Some(first) = pending.iter().find(|r| r.buffer == self.buffer) {
            return Err(
                Error::new(self.span.clone(), "buffer already reserved by defer")
                    .related(first.span.clone(), "scheduled release"),
            );
        }
        Ok(())
    }
}
