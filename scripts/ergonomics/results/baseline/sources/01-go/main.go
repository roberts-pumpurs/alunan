package main

import (
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"sort"
	"strings"
)

func search(word string) int {
	var paths []string
	err := filepath.WalkDir(".", func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if entry.IsDir() && entry.Name() == "skip" {
			return filepath.SkipDir
		}
		if entry.Type().IsRegular() {
			paths = append(paths, filepath.ToSlash(path))
		}
		return nil
	})
	if err != nil {
		return 2
	}
	sort.Strings(paths)

	var results strings.Builder
	for _, path := range paths {
		data, err := os.ReadFile(path)
		if err != nil {
			return 2
		}
		for i, line := range strings.Split(string(data), "\n") {
			if strings.Contains(line, word) {
				fmt.Fprintf(&results, "%s:%d:%s\n", path, i+1, line)
			}
		}
	}
	if results.Len() == 0 {
		return 1
	}
	if _, err := os.Stdout.WriteString(results.String()); err != nil {
		return 2
	}
	return 0
}

func main() {
	if len(os.Args) != 2 || len(os.Args[1]) < 1 || len(os.Args[1]) > 16 {
		os.Exit(2)
	}
	for _, c := range os.Args[1] {
		if c < 'a' || c > 'z' {
			os.Exit(2)
		}
	}
	os.Exit(search(os.Args[1]))
}
