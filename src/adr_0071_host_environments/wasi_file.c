// Canonical return records in the 32-bit command world.
typedef struct { uint32_t descriptor; Bytes name; } Preopen;
typedef struct { Preopen *data; size_t len; } Preopens;
typedef struct {
  uint8_t failed;
  union { uint32_t descriptor; uint8_t error; };
} FileOpen;
typedef struct {
  uint8_t failed;
  union {
    struct { Bytes bytes; uint8_t eof; };
    uint8_t error;
  };
} FileRead;
IMPORT("filesystem/preopens", "get-directories")
void wasi_directories(Preopens *);
IMPORT("filesystem/types", "[method]descriptor.open-at")
void wasi_open_at(uint32_t, uint32_t, const uint8_t *, size_t, uint32_t, uint32_t, FileOpen *);
IMPORT("filesystem/types", "[method]descriptor.read")
void wasi_read_at(uint32_t, uint64_t, uint64_t, FileRead *);
IMPORT("filesystem/types", "[resource-drop]descriptor")
void wasi_drop_file(uint32_t);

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
    result = opened.failed == 1 ? WasiFileError_Open(opened.error)
                                : WasiFileError_BindingError;
  }
  wasi_drop_file(root);
  return result;
}
