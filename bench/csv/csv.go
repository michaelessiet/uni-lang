// The CSV benchmark in Go: the same work as examples/25_csv_benchmark.uni, with the standard
// library only.
package main

import (
	"fmt"
	"os"
	"sort"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"
)

type rng struct{ state uint64 }

func (r *rng) next() uint64 {
	r.state ^= r.state >> 12
	r.state ^= r.state << 25
	r.state ^= r.state >> 27
	return r.state * 2685821657736338717
}

func (r *rng) below(n uint64) int64 { return int64(r.next() % n) }

func generate(target int) []byte {
	categories := []string{"tools", "garden", "kitchen", "books", "games", "music", "sports", "travel", "office", "health", "beauty", "pets", "toys", "auto", "home", "food"}
	r := rng{88172645463325252}
	out := make([]byte, 0, target+256)
	name := make([]byte, 0, 16)
	id := int64(0)
	out = append(out, "id,name,category,quantity,price,n\n"...)
	for len(out) < target {
		id++
		name = name[:0]
		letters := 5 + r.below(8)
		for i := int64(0); i < letters; i++ {
			name = append(name, byte(97+r.below(26)))
		}
		category := categories[r.below(16)]
		quantity := 1 + r.below(1000)
		price := float64(r.below(1000000)) / 100.0
		n := r.below(91)
		out = strconv.AppendInt(out, id, 10)
		out = append(out, ',')
		out = append(out, name...)
		out = append(out, ',')
		out = append(out, category...)
		out = append(out, ',')
		out = strconv.AppendInt(out, quantity, 10)
		out = append(out, ',')
		out = strconv.AppendFloat(out, price, 'f', 2, 64)
		out = append(out, ',')
		out = strconv.AppendInt(out, n, 10)
		out = append(out, '\n')
	}
	return out
}

type group struct {
	count   int64
	revenue float64
}

type table struct {
	quantity   []int64
	price      []float64
	n          []int64
	nameHash   uint64
	byCategory map[string]*group
}

func parse(text string) (*table, error) {
	t := &table{nameHash: 14695981039346656037, byCategory: map[string]*group{}}
	first := true
	for len(text) > 0 {
		line := text
		if i := strings.IndexByte(text, '\n'); i >= 0 {
			line, text = text[:i], text[i+1:]
		} else {
			text = ""
		}
		if first {
			first = false
			continue
		}
		fields := strings.Split(line, ",")
		if len(fields) != 6 {
			return nil, fmt.Errorf("a row has %d fields, not 6: %s", len(fields), line)
		}
		for i := 0; i < len(fields[1]); i++ {
			t.nameHash = (t.nameHash ^ uint64(fields[1][i])) * 1099511628211
		}
		quantity, err := strconv.ParseInt(fields[3], 10, 64)
		if err != nil {
			return nil, err
		}
		price, err := strconv.ParseFloat(fields[4], 64)
		if err != nil {
			return nil, err
		}
		n, err := strconv.ParseInt(fields[5], 10, 64)
		if err != nil {
			return nil, err
		}
		t.quantity = append(t.quantity, quantity)
		t.price = append(t.price, price)
		t.n = append(t.n, n)
		g := t.byCategory[fields[2]]
		if g == nil {
			g = &group{}
			t.byCategory[strings.Clone(fields[2])] = g
		}
		g.count++
		g.revenue += float64(quantity) * price
	}
	return t, nil
}

func fib(n int64) int64 {
	a, b := int64(0), int64(1)
	for i := int64(0); i < n; i++ {
		a, b = b, a+b
	}
	return a
}

func fibRecursive(n int64) int64 {
	if n < 2 {
		return n
	}
	return fibRecursive(n-1) + fibRecursive(n-2)
}

func dot(quantity, n []int64) int64 {
	total := int64(0)
	for i := range quantity {
		total += quantity[i] * n[i]
	}
	return total
}

func main() {
	megabytes := 50
	if len(os.Args) > 1 {
		megabytes, _ = strconv.Atoi(os.Args[1])
	}
	quiet := len(os.Args) > 2 && os.Args[2] == "quiet"
	dir := os.Getenv("TMPDIR")
	if dir == "" {
		dir = "/tmp"
	}
	path := fmt.Sprintf("%s/go-csv-benchmark-%d.csv", dir, megabytes)
	started := time.Now()
	last := int64(0)
	var names []string
	var times []int64
	lap := func(name string) {
		now := time.Since(started).Milliseconds()
		names = append(names, name)
		times = append(times, now-last)
		last = now
	}
	fail := func(err error) {
		fmt.Fprintln(os.Stderr, "error:", err)
		os.Exit(1)
	}
	fmt.Printf("csv benchmark: %d MB\n", megabytes)

	bytes := 0
	{
		text := generate(megabytes * 1048576)
		lap("generate")
		bytes = len(text)
		if err := os.WriteFile(path, text, 0o644); err != nil {
			fail(err)
		}
		lap("write")
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		fail(err)
	}
	text := string(raw)
	raw = nil
	lap("read")
	t, err := parse(text)
	if err != nil {
		fail(err)
	}
	lap("parse")
	rows := len(t.price)
	fmt.Printf("rows                %d\n", rows)
	fmt.Printf("bytes               %d\n", bytes)

	totalQuantity := int64(0)
	for _, q := range t.quantity {
		totalQuantity += q
	}
	low, high, sum, revenue := t.price[0], t.price[0], 0.0, 0.0
	for i, p := range t.price {
		if p < low {
			low = p
		}
		if p > high {
			high = p
		}
		sum += p
		revenue += float64(t.quantity[i]) * p
	}
	lap("sums")
	fmt.Printf("total quantity      %d\n", totalQuantity)
	fmt.Printf("price min max mean  %.2f %.2f %.4f\n", low, high, sum/float64(rows))
	fmt.Printf("revenue             %.2f\n", revenue)

	keys := make([]string, 0, len(t.byCategory))
	for k := range t.byCategory {
		keys = append(keys, k)
	}
	sort.Slice(keys, func(i, j int) bool { return t.byCategory[keys[i]].revenue > t.byCategory[keys[j]].revenue })
	for _, k := range keys[:3] {
		g := t.byCategory[k]
		fmt.Printf("category            %s %d %.2f\n", k, g.count, g.revenue)
	}
	lap("groups")

	sorted := make([]float64, rows)
	copy(sorted, t.price)
	sort.Float64s(sorted)
	lap("sort")
	fmt.Printf("median p99 price    %.2f %.2f\n", sorted[rows/2], sorted[rows*99/100])

	fibSum := int64(0)
	for _, n := range t.n {
		fibSum += fib(n)
	}
	lap("fibonacci")
	fmt.Printf("fibonacci sum       %d\n", fibSum)
	fmt.Printf("fib_recursive(35)   %d\n", fibRecursive(35))
	lap("recursion")
	fmt.Printf("name hash           %d\n", t.nameHash)

	serial := dot(t.quantity, t.n)
	var wg sync.WaitGroup
	results := make([]int64, 4)
	for part := 0; part < 4; part++ {
		lo, hi := rows*part/4, rows*(part+1)/4
		wg.Add(1)
		go func(part int) {
			defer wg.Done()
			results[part] = dot(t.quantity[lo:hi], t.n[lo:hi])
		}(part)
	}
	wg.Wait()
	parallel := results[0] + results[1] + results[2] + results[3]
	lap("threads")
	agree := "THREADS DISAGREE"
	if parallel == serial {
		agree = "threads agree"
	}
	fmt.Printf("products            %d %s\n", serial, agree)

	os.Remove(path)
	if !quiet {
		fmt.Printf("\nphase          ms\n")
		for i, name := range names {
			fmt.Printf("%-12s%5d\n", name, times[i])
		}
		fmt.Printf("total       %5d\n", time.Since(started).Milliseconds())
		var u syscall.Rusage
		syscall.Getrusage(syscall.RUSAGE_SELF, &u)
		fmt.Printf("peak memory %5d MB\n", u.Maxrss/1024)
	}
}
