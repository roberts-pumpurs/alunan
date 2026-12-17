// Canonical return records in the 32-bit command world.
typedef struct { uint32_t descriptor; Bytes name; } Preopen;
typedef struct { Preopen *data; size_t len; } Preopens;
typedef struct {
  uint8_t code;
#ifdef P3
  struct { uint8_t present; Bytes detail; } other;
#endif
} FileError;
typedef struct {
  uint8_t failed;
  union { uint32_t descriptor; FileError error; };
} FileOpen;
IMPORT("filesystem/preopens", "get-directories")
void wasi_directories(Preopens *);
IMPORT("filesystem/types", "[method]descriptor.open-at")
void wasi_open_at(uint32_t, uint32_t, const uint8_t *, size_t, uint32_t, uint32_t, FileOpen *);
IMPORT("filesystem/types", "[resource-drop]descriptor")
void wasi_drop_file(uint32_t);

#ifndef P3
typedef struct {
  uint8_t failed;
  union {
    struct { Bytes bytes; uint8_t eof; };
    uint8_t error;
  };
} FileRead;
IMPORT("filesystem/types", "[method]descriptor.read")
void wasi_read_at(uint32_t, uint64_t, uint64_t, FileRead *);
static Result read_contents(uint32_t file, Array dest) {
  size_t used = 0;
  for (;;) {
    size_t room = dest.len - used;
    // At an exact fit the host can still report eof=false. Probe one byte.
    size_t ask = !room ? 1 : room < LIMIT ? room : LIMIT;
    FileRead r;
    wasi_read_at(file, ask, used, &r);
    if (r.failed == 1)
      return WasiFileError_Read(r.error);
    if (r.failed || r.bytes.len > ask || r.eof > 1)
      return WasiFileError_BindingError;
    if (r.bytes.len > room)
      return WasiFileError_Full;
    if (r.bytes.len) {
      memcpy(dest.data + used, r.bytes.data, r.bytes.len);
      used += r.bytes.len;
    }
    if (r.eof)
      return (Result){.value = used};
    if (!r.bytes.len)
      return WasiFileError_NoProgress;
  }
}
#else
typedef struct { uint8_t failed; FileError error; } FileOutcome;
IMPORT("filesystem/types", "[method]descriptor.read-via-stream")
void wasi_file_stream(uint32_t, uint64_t, InputPair *);
IMPORT("filesystem/types", "[stream-read-0][method]descriptor.read-via-stream")
uint32_t read_file_stream(uint32_t, uint8_t *, size_t);
IMPORT("filesystem/types", "[stream-drop-readable-0][method]descriptor.read-via-stream")
void drop_file_stream(uint32_t);
IMPORT("filesystem/types", "[future-read-1][method]descriptor.read-via-stream")
uint32_t file_result(uint32_t, FileOutcome *);
IMPORT("filesystem/types", "[future-drop-readable-1][method]descriptor.read-via-stream")
void drop_file_result(uint32_t);

static Result read_bytes(uint32_t stream, Array dest) {
  size_t used = 0;
  for (;;) {
    size_t room = dest.len - used;
    uint8_t probe;
    size_t ask = !room ? 1 : room < LIMIT ? room : LIMIT;
    uint32_t status = read_file_stream(stream, room ? dest.data + used : &probe, ask);
    size_t n = status >> 4;
    uint32_t end = status & 15;
    if (n > ask || end > 1)
      return WasiFileError_BindingError;
    if (n > room)
      return WasiFileError_Full;
    used += n;
    if (end)
      return (Result){.value = used};
    if (!n)
      return WasiFileError_NoProgress;
  }
}

static Result read_contents(uint32_t file, Array dest) {
  InputPair pair;
  wasi_file_stream(file, 0, &pair);
  Result bytes = read_bytes(pair.stream, dest);
  drop_file_stream(pair.stream);
  FileOutcome outcome;
  uint32_t status = file_result(pair.future, &outcome);
  drop_file_result(pair.future);
  if (status || outcome.failed > 1)
    return WasiFileError_BindingError;
  if (outcome.failed)
    return WasiFileError_Read(outcome.error.code);
  return bytes;
}
#endif

static Result WasiFileRead_load(void *ctx, Bytes name, Array dest) {
  if (!name.len || name.data[0] == '.')
    return WasiFileError_InvalidName;
  for (size_t i = 0; i < name.len; ++i)
    if (!name.data[i] || name.data[i] == '/')
      return WasiFileError_InvalidName;

  Preopens dirs;
  listing_preopens = 1;
  preopen_used = 0;
  wasi_directories(&dirs);
  listing_preopens = 0;
  if (dirs.len != 1 || dirs.data[0].name.len != 6 ||
      memcmp(dirs.data[0].name.data, "/input", 6)) {
    for (size_t i = 0; i < dirs.len; ++i)
      wasi_drop_file(dirs.data[i].descriptor);
    return WasiFileError_Denied;
  }
  uint32_t root = dirs.data[0].descriptor;
  FileOpen opened;
  // Do not follow a symlink, create, truncate or request write rights.
  wasi_open_at(root, 0, name.data, name.len, 0, 1, &opened);
  Result result;
  if (!opened.failed) {
    result = read_contents(opened.descriptor, dest);
    wasi_drop_file(opened.descriptor);
  } else {
    result = opened.failed == 1 ? WasiFileError_Open(opened.error.code)
                                : WasiFileError_BindingError;
  }
  wasi_drop_file(root);
  return result;
}
