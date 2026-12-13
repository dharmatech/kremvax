// A khatru relay for testing Kremvax locally.
package main

import (
	"flag"
	"fmt"
	"log"
	"net/http"
	"os"

	"github.com/fiatjaf/eventstore"
	"github.com/fiatjaf/eventstore/badger"
	"github.com/fiatjaf/eventstore/lmdb"
	"github.com/fiatjaf/khatru"
)

func main() {
	addr := flag.String("addr", "127.0.0.1:7778", "listen address")
	store := flag.String("store", "lmdb", "lmdb or badger")
	path := flag.String("path", "", "database directory (required)")
	maxLimit := flag.Int("max-limit", 0, "the store's MaxLimit (0: its default)")
	flag.Parse()
	if *path == "" {
		log.Fatal("-path is required")
	}
	if err := os.MkdirAll(*path, 0o755); err != nil {
		log.Fatal(err)
	}

	var db interface {
		eventstore.Store
		eventstore.Counter
	}
	switch *store {
	case "lmdb":
		db = &lmdb.LMDBBackend{Path: *path, MaxLimit: *maxLimit}
	case "badger":
		db = &badger.BadgerBackend{Path: *path, MaxLimit: *maxLimit}
	default:
		log.Fatalf("unknown store %q", *store)
	}
	if err := db.Init(); err != nil {
		log.Fatal(err)
	}

	relay := khatru.NewRelay()
	relay.StoreEvent = append(relay.StoreEvent, db.SaveEvent)
	relay.QueryEvents = append(relay.QueryEvents, db.QueryEvents)
	relay.CountEvents = append(relay.CountEvents, db.CountEvents)
	relay.DeleteEvent = append(relay.DeleteEvent, db.DeleteEvent)
	relay.ReplaceEvent = append(relay.ReplaceEvent, db.ReplaceEvent)

	fmt.Printf("khatru (%s) running on ws://%s\n", *store, *addr)
	log.Fatal(http.ListenAndServe(*addr, relay))
}
