package main

import (
	"fmt"

	"github.com/fogleman/gg"
	"github.com/fogleman/ln/ln"
	"golang.org/x/image/font"
	"golang.org/x/image/font/gofont/gomedium"
	"golang.org/x/image/font/gofont/gomono"
	"golang.org/x/image/font/gofont/goregular"
	"golang.org/x/image/font/opentype"
)

const (
	socialWidth  = 1200
	socialHeight = 630
	graphite     = "#0b1422"
	copper       = "#a53611"
	muted        = "#4b5e76"
	paper        = "#f1f4f8"
	rule         = "#c9d3df"
)

func writeSocial(path string, plot terrainPlot) error {
	dc := gg.NewContext(socialWidth, socialHeight)
	dc.SetHexColor(paper)
	dc.Clear()
	dc.SetLineJoinRound()

	title, err := openFace(gomedium.TTF, 80)
	if err != nil {
		return err
	}
	defer title.Close()
	body, err := openFace(goregular.TTF, 25)
	if err != nil {
		return err
	}
	defer body.Close()
	label, err := openFace(gomono.TTF, 15)
	if err != nil {
		return err
	}
	defer label.Close()

	outline(dc, rule, 39.5, 39.5, 1121, 551)
	line(dc, rule, 39, 109, 1161, 109)
	line(dc, rule, 39, 524, 1161, 524)
	chip(dc, 68, 65)

	dc.SetFontFace(label)
	writeText(dc, graphite, "BOUNDARY / FPGA", 109, 80)
	writeTextRight(dc, muted, "RTL ORDER-ENTRY GATE", 1131, 80)

	dc.SetFontFace(title)
	writeText(dc, graphite, "Gate", 68, 258)
	writeText(dc, graphite, "workbench", 68, 339)
	titleWidth, _ := dc.MeasureString("workbench")
	writeText(dc, copper, ".", 68+titleWidth, 339)

	dc.SetFontFace(body)
	writeText(dc, muted, "Test synthetic orders against the", 72, 402)
	writeText(dc, muted, "SystemVerilog gate in WebAssembly.", 72, 435)

	dc.SetFontFace(label)
	drawScope(dc, plot)
	drawStages(dc)
	return dc.SavePNG(path)
}

func openFace(data []byte, size float64) (font.Face, error) {
	parsed, err := opentype.Parse(data)
	if err != nil {
		return nil, fmt.Errorf("parse preview font: %w", err)
	}
	return opentype.NewFace(parsed, &opentype.FaceOptions{Size: size, DPI: 72, Hinting: font.HintingNone})
}

func drawScope(dc *gg.Context, plot terrainPlot) {
	const left, top, width, height = 554, 146, 578, 341
	dc.SetHexColor(graphite)
	dc.DrawRoundedRectangle(left, top, width, height, 7)
	dc.Fill()

	const gridLeft, gridTop, gridWidth, gridHeight = 578.5, 199.5, 529, 240
	for x := gridLeft + 23; x < gridLeft+gridWidth; x += 23 {
		line(dc, "#223247", x, gridTop, x, gridTop+gridHeight)
	}
	for y := gridTop + 24; y < gridTop+gridHeight; y += 24 {
		line(dc, "#223247", gridLeft, y, gridLeft+gridWidth, y)
	}
	outline(dc, "#455973", gridLeft, gridTop, gridWidth, gridHeight)
	for x := gridLeft; x <= gridLeft+gridWidth; x += 23 {
		line(dc, "#8093ad", x, gridTop+gridHeight, x, gridTop+gridHeight+4)
	}
	for y := gridTop; y <= gridTop+gridHeight; y += 24 {
		line(dc, "#8093ad", gridLeft-4, y, gridLeft, y)
	}

	dc.SetHexColor("#ffd5bc")
	dc.DrawCircle(581.5, 174.5, 3)
	dc.Fill()
	writeText(dc, "#c9d3df", "TOPOGRAPHIC STUDY", 596, 180)
	writeTextRight(dc, "#ffd5bc", "LINE PLOT", 1109, 180)

	polylines(dc, plot.sections, "#ff8a52", 0.85, 580, 230, 0.674)
	polylines(dc, plot.profiles, "#ffd5bc", 1.05, 580, 230, 0.674)
	for _, x := range []float64{597.5, 1088.5} {
		for _, y := range []float64{218.5, 420.5} {
			line(dc, "#99adc6", x-4, y, x+4, y)
			line(dc, "#99adc6", x, y-4, x, y+4)
		}
	}
}

func drawStages(dc *gg.Context) {
	stages := []struct{ code, label string }{
		{"RX", "INGRESS"}, {"AUTH", "SESSION"}, {"RISK", "POLICY"}, {"TX", "EGRESS"},
	}
	for index, stage := range stages {
		x := 70 + float64(index)*276
		writeText(dc, copper, stage.code, x, 563)
		writeText(dc, graphite, stage.label, x+56, 563)
		if index < len(stages)-1 {
			line(dc, rule, x+146, 557.5, x+241, 557.5)
			line(dc, rule, x+235, 553.5, x+241, 557.5)
			line(dc, rule, x+235, 561.5, x+241, 557.5)
		}
	}
}

func chip(dc *gg.Context, x, y float64) {
	outline(dc, graphite, x, y, 22, 22)
	outline(dc, copper, x+6, y+6, 10, 10)
	for _, pin := range []float64{5, 11, 17} {
		line(dc, graphite, x-4, y+pin, x, y+pin)
		line(dc, graphite, x+22, y+pin, x+26, y+pin)
		line(dc, graphite, x+pin, y-4, x+pin, y)
		line(dc, graphite, x+pin, y+22, x+pin, y+26)
	}
}

func line(dc *gg.Context, ink string, x1, y1, x2, y2 float64) {
	dc.SetHexColor(ink)
	dc.SetLineWidth(1)
	dc.DrawLine(x1, y1, x2, y2)
	dc.Stroke()
}

func outline(dc *gg.Context, ink string, x, y, w, h float64) {
	dc.SetHexColor(ink)
	dc.SetLineWidth(1)
	dc.DrawRectangle(x, y, w, h)
	dc.Stroke()
}

func writeText(dc *gg.Context, ink, text string, x, y float64) {
	dc.SetHexColor(ink)
	dc.DrawString(text, x, y)
}

func writeTextRight(dc *gg.Context, ink, text string, x, y float64) {
	dc.SetHexColor(ink)
	dc.DrawStringAnchored(text, x, y, 1, 0)
}

func polylines(dc *gg.Context, paths ln.Paths, ink string, width, x, y, scale float64) {
	dc.SetHexColor(ink)
	dc.SetLineWidth(width)
	dc.SetLineCapRound()
	for _, path := range paths {
		dc.MoveTo(x+path[0].X*scale, y+path[0].Y*scale)
		for _, point := range path[1:] {
			dc.LineTo(x+point.X*scale, y+point.Y*scale)
		}
	}
	dc.Stroke()
}
