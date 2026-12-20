use super::*;
use crate::{adr_0031_grant_identity::FileScope, data::PathCheck, stream::Failure};

impl Function<'_> {
    pub(super) fn file_op(&mut self, inst: &Instruction) -> Result<bool, String> {
        let dst = inst.dest;
        match &inst.op {
            Op::LendFile(file) => {
                let word = usize::from(self.ty(*file).file_result());
                let fd = self.load(*file, word);
                self.store(dst, 0, &fd);
            }
            // The standalone launcher has no embedding callbacks. It cannot
            // acquire a directory or borrow an append handle from its caller.
            Op::OpenFile { denied, .. } if !crate::host::native(self.program) => {
                self.file_failure(dst, *denied);
            }
            Op::FileAppend(..) | Op::FileAppendSome(..) if !crate::host::native(self.program) => {
                self.store(dst, 0, &(Errors::WRITE.tag() << 16).to_string());
                self.store(dst, 1, "13"); // EACCES
            }
            Op::FileAppend(file, data) => self.runtime(
                "file_append",
                &[self.ptr(dst), self.ptr(*file), self.ptr(*data)],
            ),
            Op::FileAppendSome(file, data) => self.runtime(
                "file_append_some",
                &[self.ptr(dst), self.ptr(*file), self.ptr(*data)],
            ),
            Op::FileRead(file, Some(offset), data) => self.runtime(
                "file_read_at",
                &[
                    self.ptr(dst),
                    self.ptr(*file),
                    self.ptr(*offset),
                    self.ptr(*data),
                ],
            ),
            Op::FileRead(file, None, data) => {
                self.runtime(
                    "file_read",
                    &[self.ptr(dst), self.ptr(*file), self.ptr(*data)],
                );
            }
            Op::SyncFile(file, failed) => {
                self.file_call(dst, *failed, "sync_file", &[self.ptr(dst), self.ptr(*file)]);
            }
            Op::CloseFile(file, failed) => {
                self.file_call(
                    dst,
                    *failed,
                    "close_file",
                    &[self.ptr(dst), self.ptr(*file)],
                );
            }
            Op::OpenFile {
                dir,
                path,
                pattern,
                denied,
            } => {
                let name = if self.ty(*dir).file_policy().unwrap().read_only {
                    "open_read"
                } else {
                    "open_append"
                };
                let args = [self.ptr(dst), self.ptr(*dir), self.ptr(*path)];
                match pattern {
                    PathCheck::Proven => self.file_call(dst, *denied, name, &args),
                    PathCheck::Raw(Some((_, rule))) => {
                        let bytes = self.literal(rule);
                        let pattern = self.alloca(16);
                        let len = self.addr(&pattern, 1);
                        self.emit(format!("store ptr {bytes}, ptr {pattern}"));
                        self.emit(format!("store i64 {}, ptr {len}", rule.len()));
                        let matched = self.alloca(8);
                        self.runtime("matches_path", &[matched.clone(), self.ptr(*path), pattern]);
                        let flag = self.value(format!("load i64, ptr {matched}"));
                        let ok = self.value(format!("icmp ne i64 {flag}, 0"));
                        let id = dst.into_raw().into_u32();
                        self.emit(format!("br i1 {ok}, label %open{id}, label %denied{id}"));
                        self.emit(format!("denied{id}:"));
                        self.file_failure(dst, *denied);
                        self.emit(format!("br label %opened{id}"));
                        self.emit(format!("open{id}:"));
                        self.file_call(dst, *denied, name, &args);
                        self.emit(format!("br label %opened{id}"));
                        self.emit(format!("opened{id}:"));
                    }
                    PathCheck::Checked(_) | PathCheck::Raw(None) => {
                        return Err("unresolved directory path policy".into());
                    }
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn file_failure(&mut self, dst: LocalId, failure: Failure) -> usize {
        let Failure::Variant(member, index) = failure else {
            unreachable!()
        };
        self.store(dst, 0, &(member.tag() << 16).to_string());
        self.store(dst, 1, &index.to_string());
        index
    }

    fn file_call(&mut self, dst: LocalId, failure: Failure, name: &str, args: &[String]) {
        // The runtime clears the header on success and replaces only the variant on error.
        let fallback = self.file_failure(dst, failure);
        self.runtime(name, args);
        if !self.program.aliases.visibility.modular {
            let header = self.load(dst, 0);
            let value = self.load(dst, 1);
            let ok = self.value(format!("icmp eq i64 {header}, 0"));
            let payload = self.value(format!("select i1 {ok}, i64 {value}, i64 {fallback}"));
            self.store(dst, 1, &payload);
        }
    }

    pub(super) fn directory(&mut self, scope: FileScope) -> Result<String, String> {
        let entry = self.program.command.ok_or(crate::compiler::ENTRY_ERROR)?;
        let mut scopes = self.program.signatures[entry]
            .params
            .iter()
            .filter_map(|(_, ty)| {
                if let Ty::AppendDir(scope) = ty {
                    Some(*scope)
                } else {
                    None
                }
            });
        let i = scopes
            .position(|s| s == scope)
            .ok_or("unknown command directory")?;
        let more = scopes.next().is_some();
        let mut key = crate::host::directory_key(self.program, scope);
        key.push('\0');
        let key = self.literal(key.as_bytes());
        let dir = self.alloca(8);
        self.runtime("directory", &[dir.clone(), key]);
        let fd = self.value(format!("load i64, ptr {dir}"));
        let failed = self.value(format!("icmp slt i64 {fd}, 0"));
        self.emit(format!(
            "br i1 {failed}, label %unwind{i}, label %granted{i}"
        ));
        if i == 0 {
            self.emit("unwind0:");
            self.emit("ret i32 2");
        }
        if more {
            self.emit(format!("unwind{}:", i + 1));
            self.close_directory(&dir);
            self.emit(format!("br label %unwind{i}"));
        }
        self.emit(format!("granted{i}:"));
        Ok(dir)
    }

    fn close_directory(&mut self, dir: &str) -> String {
        let out = self.alloca(8);
        self.runtime("close_directory", &[out.clone(), dir.to_owned()]);
        self.value(format!("load i64, ptr {out}"))
    }

    pub(super) fn close_directories(&mut self, dirs: &[String], status: &str) -> String {
        let mut status = status.to_owned();
        for dir in dirs.iter().rev() {
            let closed = self.close_directory(dir);
            let ok = self.value(format!("icmp eq i64 {closed}, 0"));
            status = self.value(format!("select i1 {ok}, i32 {status}, i32 2"));
        }
        status
    }
}
