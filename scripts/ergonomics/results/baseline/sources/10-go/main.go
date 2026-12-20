package main

import (
	"io"
	"os"
)

func acquire(lease string) bool {
	if _, err := os.Stdout.WriteString(lease); err != nil {
		return false
	}
	var reply [1]byte
	_, err := io.ReadFull(os.Stdin, reply[:])
	return err == nil && reply[0] == '+'
}

func main() {
	if !acquire("A") {
		os.Exit(2)
	}
	if !acquire("B") {
		os.Stdout.WriteString("a")
		os.Exit(2)
	}
	if _, err := os.Stdout.WriteString("!ba"); err != nil {
		os.Exit(2)
	}
}
