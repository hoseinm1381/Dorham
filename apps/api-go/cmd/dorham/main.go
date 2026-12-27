package main

import (
	"fmt"
	"log"
	"net"
	"net/http"
	"os"
	"os/signal"
	"syscall"

	backend "dorham.local/backend/internal/backend"
	"github.com/joho/godotenv"
)

func main() {
	defer func() {
		if v := recover(); v != nil {
			log.Printf("startup failed: %v", v)
			os.Exit(1)
		}
	}()
	_ = godotenv.Load()
	c, err := backend.LoadConfigE()
	if err != nil {
		log.Printf("startup failed: %v", err)
		os.Exit(1)
	}
	if len(os.Args) > 1 {
		switch os.Args[1] {
		case "backup":
			if len(os.Args) != 3 {
				log.Print("usage: dorham backup <new-private.sqlite>")
				os.Exit(1)
			}
			if err := backend.OfflineBackupE(c, os.Args[2]); err != nil {
				log.Printf("backup failed: %v", err)
				os.Exit(1)
			}
			return
		case "migrate":
			db := backend.OpenDB(c)
			dialect := db.Dialect
			db.Close()
			log.Printf("Schema ready (%s).", dialect)
			return
		}
	}
	a := backend.NewApp(c)
	defer a.Close()
	listener, e := net.Listen("tcp", fmt.Sprintf("%s:%d", c.Host, c.Port))
	if e != nil {
		a.Close()
		log.Printf("startup failed: %v", e)
		os.Exit(1)
	}
	done := make(chan os.Signal, 1)
	signal.Notify(done, os.Interrupt, syscall.SIGTERM)
	go func() { <-done; a.Close() }()
	log.Printf("Dorham %s Go backend ready on %s database=%s", backend.Version, listener.Addr(), a.DB.Dialect)
	if e = a.Serve(listener); e != nil && e != http.ErrServerClosed {
		a.Close()
		log.Printf("server error: %v", e)
		os.Exit(1)
	}
}
