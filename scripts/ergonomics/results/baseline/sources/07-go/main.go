package main

import (
	"fmt"
	"io"
	"maps"
	"os"
	"slices"
	"strings"
)

func recoverStore(log string) map[string]string {
	records := strings.Split(log, "\n")
	// The last fragment has no terminating LF, even if it reads "commit".
	records = records[:len(records)-1]
	for len(records) > 0 && records[len(records)-1] != "commit" {
		records = records[:len(records)-1]
	}

	store := make(map[string]string)
	for _, record := range records {
		op, args, _ := strings.Cut(record, " ")
		switch op {
		case "put":
			key, value, _ := strings.Cut(args, " ")
			store[key] = value
		case "del":
			delete(store, args)
		}
	}
	return store
}

func main() {
	log, err := io.ReadAll(os.Stdin)
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}

	store := recoverStore(string(log))
	for _, key := range slices.Sorted(maps.Keys(store)) {
		fmt.Println(key, store[key])
	}
}
