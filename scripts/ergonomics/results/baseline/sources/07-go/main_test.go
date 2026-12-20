package main

import (
	"maps"
	"testing"
)

func TestInterruptedTransaction(t *testing.T) {
	const log = "put a old\ncommit\nput a new\nput b added\ndel a\n"
	const commit = "commit\n"
	for i := 0; i < len(commit); i++ {
		got := recoverStore(log + commit[:i])
		if !maps.Equal(got, map[string]string{"a": "old"}) {
			t.Errorf("after %q, got %v, want only a old", commit[:i], got)
		}
	}
	if got := recoverStore(log + commit); !maps.Equal(got, map[string]string{"b": "added"}) {
		t.Errorf("after commit, got %v, want only b added", got)
	}
}

func TestCommitAsData(t *testing.T) {
	if got := recoverStore("put commit commit\n"); len(got) != 0 {
		t.Errorf("recovered uncommitted data %v", got)
	}
}

func TestReplayOrder(t *testing.T) {
	got := recoverStore("put a first\nput b first\ncommit\ncommit\ndel a\nput a last\nput b last\ncommit\n")
	want := map[string]string{"a": "last", "b": "last"}
	if !maps.Equal(got, want) {
		t.Errorf("got %v, want %v", got, want)
	}
}
