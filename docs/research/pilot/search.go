package main

import (
	"io"
	"os"
)

func matches(line, pattern []byte) bool {
	for start := 0; start <= len(line)-len(pattern); start++ {
		i := 0
		for i < len(pattern) && line[start+i] == pattern[i] {
			i++
		}
		if i == len(pattern) {
			return true
		}
	}
	return false
}

func search(pattern []byte) int {
	status := 1
	report := func(line []byte) {
		if matches(line, pattern) {
			if _, err := os.Stdout.Write(line); err != nil {
				os.Exit(2)
			}
			if _, err := os.Stdout.Write([]byte{'\n'}); err != nil {
				os.Exit(2)
			}
			status = 0
		}
	}
	var pending []byte
	var chunk [8192]byte
	for {
		n, err := os.Stdin.Read(chunk[:])
		if err == io.EOF {
			break
		}
		if err != nil {
			return 2
		}
		start := 0
		for end, b := range chunk[:n] {
			if b != '\n' {
				continue
			}
			line := chunk[start:end]
			if len(pending) > 0 {
				pending = append(pending, line...)
				line = pending
			}
			report(line)
			pending = pending[:0]
			start = end + 1
		}
		pending = append(pending, chunk[start:n]...)
	}
	if len(pending) > 0 {
		report(pending)
	}
	return status
}

func main() {
	if len(os.Args) != 2 {
		os.Exit(2)
	}
	pattern := []byte(os.Args[1])
	if len(pattern) == 0 || matches(pattern, []byte{'\n'}) {
		os.Exit(2)
	}
	os.Exit(search(pattern))
}
