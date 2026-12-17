use crate::{compiler::RecordValue, stream::Failure};

/// The host returns an empty block with at least the requested capacity.
pub trait Allocator {
    fn allocate(&mut self, capacity: usize) -> Result<Vec<u8>, Failure>;
    fn free(&mut self, block: Vec<u8>);

    fn allocate_records<'a>(
        &mut self,
        _count: usize,
        _bytes: usize,
    ) -> Result<Vec<RecordValue<'a>>, Failure> {
        Err(Failure::OutOfMemory)
    }

    fn free_records(&mut self, block: Vec<RecordValue<'_>>) {
        drop(block);
    }
}

// The interpreter keeps guest bytes in host Vecs. Charge their exact
// requested sizes to the same bump cursor as the native arena.
pub struct Fixed {
    capacity: usize,
    remaining: std::cell::Cell<usize>,
    #[cfg(test)]
    live: std::cell::RefCell<std::collections::HashSet<*const u8>>,
}

impl Fixed {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            remaining: std::cell::Cell::new(capacity),
            #[cfg(test)]
            live: Default::default(),
        }
    }

    pub fn reset(&self) {
        #[cfg(test)]
        assert!(
            self.live.borrow().is_empty(),
            "reset with live arena blocks"
        );
        self.remaining.set(self.capacity);
    }

    fn allocate_block<T>(&self, count: usize, bytes: usize) -> Result<Vec<T>, Failure> {
        let left = self
            .remaining
            .get()
            .checked_sub(bytes)
            .ok_or(Failure::OutOfMemory)?;
        let block = reserve::<T>(count)?;
        #[cfg(test)]
        assert!(self.live.borrow_mut().insert(block.as_ptr().cast()));
        self.remaining.set(left);
        Ok(block)
    }

    fn release_block<T>(&self, block: Vec<T>) {
        #[cfg(test)]
        assert!(
            self.live.borrow_mut().remove(&block.as_ptr().cast()),
            "block belongs to another arena or was already released"
        );
        drop(block);
    }
}

impl Allocator for &Fixed {
    fn allocate(&mut self, capacity: usize) -> Result<Vec<u8>, Failure> {
        self.allocate_block(capacity, capacity)
    }

    fn free(&mut self, block: Vec<u8>) {
        self.release_block(block);
    }

    fn allocate_records<'a>(
        &mut self,
        count: usize,
        bytes: usize,
    ) -> Result<Vec<RecordValue<'a>>, Failure> {
        self.allocate_block(count, bytes)
    }

    fn free_records(&mut self, block: Vec<RecordValue<'_>>) {
        self.release_block(block);
    }
}

fn reserve<T>(count: usize) -> Result<Vec<T>, Failure> {
    let mut block = Vec::new();
    block
        .try_reserve_exact(count)
        .map_err(|_| Failure::OutOfMemory)?;
    Ok(block)
}

pub struct System;

impl Allocator for System {
    fn allocate(&mut self, capacity: usize) -> Result<Vec<u8>, Failure> {
        reserve(capacity)
    }

    fn free(&mut self, block: Vec<u8>) {
        drop(block);
    }

    fn allocate_records<'a>(
        &mut self,
        count: usize,
        _bytes: usize,
    ) -> Result<Vec<RecordValue<'a>>, Failure> {
        reserve(count)
    }
}

#[derive(Default)]
pub struct Buffer(Vec<u8>);

impl Buffer {
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn concat<'a>(
        parts: impl Iterator<Item = &'a [u8]> + Clone,
        allocator: &mut dyn Allocator,
    ) -> Result<Self, Failure> {
        let size = crate::adr_0026_owned_strings::total(parts.clone().map(<[u8]>::len))?;
        if size == 0 {
            return Ok(Self::default());
        }
        let mut block = allocator.allocate(size)?;
        assert!(block.is_empty() && block.capacity() >= size);
        for part in parts {
            block.extend_from_slice(part);
        }
        Ok(Self(block))
    }

    pub fn append(
        &mut self,
        bytes: &[u8],
        allocator: Option<&mut dyn Allocator>,
    ) -> Result<(), Failure> {
        if bytes.len() > self.0.capacity() - self.0.len() {
            let allocator = allocator.ok_or(Failure::Full)?;
            let required = self
                .0
                .len()
                .checked_add(bytes.len())
                .ok_or(Failure::OutOfMemory)?;
            let capacity = required.max(self.0.capacity().saturating_mul(2));
            let mut next = allocator.allocate(capacity)?;
            // The old allocation stays valid until the replacement succeeds.
            assert!(next.is_empty() && next.capacity() >= required);
            next.extend_from_slice(&self.0);
            let old = std::mem::replace(&mut self.0, next);
            if old.capacity() != 0 {
                allocator.free(old);
            }
        }
        self.0.extend_from_slice(bytes);
        Ok(())
    }

    pub fn free(self, allocator: &mut dyn Allocator) {
        if self.0.capacity() != 0 {
            allocator.free(self.0);
        }
    }
}

// Guest allocations use the target record layout. Interpreter values have
// their own host representation, just as they do in a local variable.
pub struct Sequence<'a> {
    items: Vec<RecordValue<'a>>,
    capacity: usize,
    stride: usize,
}

impl<'a> Sequence<'a> {
    pub fn new(stride: usize) -> Self {
        Self {
            items: Vec::new(),
            capacity: 0,
            stride,
        }
    }

    pub fn items(&self) -> &[RecordValue<'a>] {
        &self.items
    }

    pub fn replace(&mut self, index: usize, item: RecordValue<'a>) {
        self.items[index] = item;
    }

    pub fn append(
        &mut self,
        item: RecordValue<'a>,
        allocator: &mut dyn Allocator,
    ) -> Result<(), Failure> {
        if self.items.len() == self.capacity {
            let capacity = self
                .capacity
                .checked_mul(2)
                .ok_or(Failure::OutOfMemory)?
                .max(1);
            let bytes = capacity
                .checked_mul(self.stride)
                .filter(|&n| n <= crate::adr_0069_compilation_targets::maximum())
                .ok_or(Failure::OutOfMemory)?;
            let mut next = allocator.allocate_records(capacity, bytes)?;
            assert!(next.is_empty() && next.capacity() >= capacity);
            next.append(&mut self.items);
            let old = std::mem::replace(&mut self.items, next);
            if self.capacity != 0 {
                allocator.free_records(old);
            }
            self.capacity = capacity;
        }
        self.items.push(item);
        Ok(())
    }

    pub fn free(self, allocator: &mut dyn Allocator) {
        if self.capacity != 0 {
            allocator.free_records(self.items);
        }
    }
}

#[cfg(test)]
mod tests;
