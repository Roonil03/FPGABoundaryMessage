package main

import (
	"flag"
	"fmt"
	"log"
	"path/filepath"
)

func main() {
	flag.Usage = func() {
		fmt.Fprintln(flag.CommandLine.Output(), "Generate terrain.svg and social.png from the Boundary FPGA artwork source.")
		flag.PrintDefaults()
	}
	output := flag.String("out", "..", "existing output directory")
	flag.Parse()

	plot, err := renderTerrain()
	if err != nil {
		log.Fatal(err)
	}
	if err := writeTerrain(filepath.Join(*output, "terrain.svg"), plot); err != nil {
		log.Fatal(err)
	}
	if err := writeSocial(filepath.Join(*output, "social.png"), plot); err != nil {
		log.Fatal(err)
	}
}
