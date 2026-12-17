package probe

/*
#cgo !entropy pkg-config: openssl
#include "client.h"
*/
import "C"

import (
	"bufio"
	"io"
	"net"
	"unsafe"
)

func version() string { return C.GoString(C.OpenSSL_version(C.OPENSSL_VERSION)) }

type result struct {
	status   string
	offered  int
	response string
}

func exchange(conn net.Conn, root []byte, now int64) result {
	var c C.Client
	defer C.release(&c)
	der := (*C.uchar)(unsafe.Pointer(unsafe.SliceData(root)))
	if C.start(&c, der, C.long(len(root)), C.time_t(now)) != 1 {
		return result{status: "setup", offered: int(c.offered)}
	}

	// Read ahead one server flight so an alert can cross a synchronous pipe.
	input := bufio.NewReaderSize(conn, 16384)
	var fragment [17]byte
	data := unsafe.Pointer(&fragment[0])
	for {
		status := C.GoString(C.step(&c))
		pending := C.BIO_ctrl_pending(c.wire)
		if status == "drain" && pending == 0 {
			panic("no ciphertext to drain")
		}
		for pending > 0 && status != "truncated" {
			n := C.BIO_read(c.wire, data, C.int(len(fragment)))
			if n <= 0 {
				panic("BIO_read")
			}
			if written, err := conn.Write(fragment[:n]); err != nil {
				panic(err)
			} else if written != int(n) {
				panic(io.ErrShortWrite)
			}
			pending -= C.size_t(n)
		}
		switch status {
		case "read":
			limit := min(len(fragment), int(C.BIO_ctrl_get_write_guarantee(c.wire)))
			if limit == 0 {
				panic("full input BIO")
			}
			n, err := input.Read(fragment[:limit])
			if n > 0 {
				if C.BIO_write(c.wire, data, C.int(n)) != C.int(n) {
					panic("BIO_write")
				}
			} else if err != io.EOF || C.end_input(&c) != 1 {
				panic("missing ciphertext or EOF")
			}
		case "drain", "again":
		default:
			response := C.GoStringN((*C.char)(unsafe.Pointer(&c.response[0])), C.int(c.received))
			return result{status, int(c.offered), response}
		}
	}
}
