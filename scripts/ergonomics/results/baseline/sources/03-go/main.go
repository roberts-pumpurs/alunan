package main

import (
	"encoding/binary"
	"io"
	"os"
)

const maxPayload = 1024

func main() {
	var header [2]byte
	var record [maxPayload + 1]byte
	for {
		_, err := io.ReadFull(os.Stdin, header[:])
		if err == io.EOF {
			return
		}
		if err != nil {
			os.Exit(2)
		}

		n := binary.BigEndian.Uint16(header[:])
		if n > maxPayload {
			os.Exit(2)
		}
		if _, err := io.ReadFull(os.Stdin, record[:n]); err != nil {
			os.Exit(2)
		}
		record[n] = '\n'
		if _, err := os.Stdout.Write(record[:n+1]); err != nil {
			os.Exit(1)
		}
	}
}
