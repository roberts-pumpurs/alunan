pub struct Buffer<'a>(&'a mut usize);

impl Buffer<'_> {
    fn free(self) {
        *self.0 += 1;
    }
}

#[derive(Debug, PartialEq)]
pub struct WriteError;

pub fn function_exit(
    pending: Buffer<'_>,
    write: Result<(), WriteError>,
) -> Result<bool, WriteError> {
    write?;
    pending.free();
    Ok(true)
}

pub fn local_exit(pending: Buffer<'_>, write: Result<(), WriteError>) -> Result<bool, WriteError> {
    let result = match write {
        Ok(()) => Ok(true),
        Err(error) => Err(error),
    };
    pending.free();
    result
}

#[test]
fn failed_write_reaches_only_the_local_release() {
    let mut releases = 0;
    assert_eq!(
        function_exit(Buffer(&mut releases), Err(WriteError)),
        Err(WriteError)
    );
    assert_eq!(releases, 0);
    assert_eq!(
        local_exit(Buffer(&mut releases), Err(WriteError)),
        Err(WriteError)
    );
    assert_eq!(releases, 1);
}

#[test]
fn successful_write_reaches_either_release_once() {
    for run in [function_exit, local_exit] {
        let mut releases = 0;
        assert_eq!(run(Buffer(&mut releases), Ok(())), Ok(true));
        assert_eq!(releases, 1);
    }
}
