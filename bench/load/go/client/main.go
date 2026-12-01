// The Go net/http client baseline for bench/load/client_load.uni: the same requests, with the
// same number of tasks and connections.
//
//	go run ./client http://127.0.0.1:18080 100000 1000 64
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"os"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

func main() {
	base, total, atOnce, perHost := "http://127.0.0.1:18080", 100000, 1000, 64
	if len(os.Args) > 1 {
		base = os.Args[1]
	}
	if len(os.Args) > 4 {
		total, _ = strconv.Atoi(os.Args[2])
		atOnce, _ = strconv.Atoi(os.Args[3])
		perHost, _ = strconv.Atoi(os.Args[4])
	}
	tr := &http.Transport{MaxConnsPerHost: perHost, MaxIdleConnsPerHost: perHost}
	c := &http.Client{Transport: tr}
	var ok, wrong, failed int64
	each := total / atOnce
	start := time.Now()
	var wg sync.WaitGroup
	for k := 0; k < atOnce; k++ {
		wg.Add(1)
		go func(first int) {
			defer wg.Done()
			for i := first; i < first+each; i++ {
				body := fmt.Sprintf(`{"n":%d,"pad":"%s"}`, i, strings.Repeat("x", i%200))
				res, err := c.Post(base+"/echo", "application/json", bytes.NewBufferString(body))
				if err != nil {
					atomic.AddInt64(&failed, 1)
					continue
				}
				data, _ := io.ReadAll(res.Body)
				res.Body.Close()
				var v struct{ N int }
				if json.Unmarshal(data, &v) == nil && v.N == i && res.StatusCode == 200 {
					atomic.AddInt64(&ok, 1)
				} else {
					atomic.AddInt64(&wrong, 1)
				}
			}
		}(k * each)
	}
	wg.Wait()
	ms := time.Since(start).Milliseconds()
	fmt.Printf("go client: %d tasks x %d requests, MaxConnsPerHost %d: %d ok, %d wrong, %d failed in %d ms = %d requests/s\n",
		atOnce, each, perHost, ok, wrong, failed, ms, ok*1000/ms)
}
