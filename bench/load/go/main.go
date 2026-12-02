// The Go net/http baseline for bench/load: the same four routes as ../server.uni.
//
//	go build -o server-go . && ./server-go 8081 [cert.pem key.pem]
package main

import (
	"encoding/json"
	"fmt"
	"net/http"
	"os"
	"time"
)

func main() {
	port := "8081"
	if len(os.Args) > 1 {
		port = os.Args[1]
	}
	mux := http.NewServeMux()
	mux.HandleFunc("GET /plaintext", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/plain; charset=utf-8")
		w.Write([]byte("Hello, World!"))
	})
	mux.HandleFunc("POST /echo", func(w http.ResponseWriter, r *http.Request) {
		var v any
		if err := json.NewDecoder(r.Body).Decode(&v); err != nil {
			http.Error(w, err.Error(), 400)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		json.NewEncoder(w).Encode(v)
	})
	mux.HandleFunc("GET /sleep", func(w http.ResponseWriter, r *http.Request) {
		time.Sleep(10 * time.Millisecond)
		w.Write([]byte("slept"))
	})
	mux.HandleFunc("GET /stream", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/plain")
		f := w.(http.Flusher)
		for i := 0; i < 8; i++ {
			fmt.Fprintf(w, "chunk %d of a streamed response\n", i)
			f.Flush()
		}
	})
	s := &http.Server{Addr: ":" + port, Handler: mux, IdleTimeout: 120 * time.Second}
	fmt.Println("listening on", port)
	var err error
	if len(os.Args) > 3 {
		err = s.ListenAndServeTLS(os.Args[2], os.Args[3])
	} else {
		err = s.ListenAndServe()
	}
	fmt.Println(err)
}
