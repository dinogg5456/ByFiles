# Creates files with Word, Excel and PowerPoint, or opens the changed ones and writes down what they show.
# Only ends the programs it started. PowerPoint shares one process with the user, so it may stay.
param([string]$Step, [string]$Dir)
$ErrorActionPreference = 'Stop'
$e = [string][char]0xE9
$name = "Juan P${e}rez"
$log = New-Object System.Collections.Generic.List[string]
function Note($key, $text) { $log.Add($key + '=' + ([string]$text -replace '[\r\n\v\x07]+', '/' -replace '[\x00-\x08\x0E-\x1F]', '')) }

function Use-Word($work) {
    $app = New-Object -ComObject Word.Application
    try { $app.Visible = $false; $app.DisplayAlerts = 0; $app.AutomationSecurity = 3; & $work $app }
    finally { $app.Quit([ref]0); [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($app) }
}
function Use-Excel($work) {
    $app = New-Object -ComObject Excel.Application
    try { $app.Visible = $false; $app.DisplayAlerts = $false; $app.AutomationSecurity = 3; & $work $app }
    finally { $app.Quit(); [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($app) }
}
function Use-PowerPoint($work) {
    $theirs = @(Get-Process POWERPNT -ErrorAction SilentlyContinue).Count -gt 0
    $app = New-Object -ComObject PowerPoint.Application
    try { & $work $app }
    finally {
        if (-not $theirs -and $app.Presentations.Count -eq 0) { $app.Quit() }
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($app)
    }
}

if ($Step -eq 'make') {
    Use-Word {
        param($app)
        $d = $app.Documents.Add()
        $title = [System.__ComObject].InvokeMember('Item', 'GetProperty', $null, $d.BuiltInDocumentProperties, @('Title'))
        [System.__ComObject].InvokeMember('Value', 'SetProperty', $null, $title, @("Contrato de $name"))
        $s = $app.Selection
        $s.TypeText('Yo, Juan '); $s.Font.Bold = 1; $s.TypeText("P${e}"); $s.Font.Bold = 0; $s.TypeText("rez, firmo.`tFin")
        1..3 | ForEach-Object { $s.TypeParagraph() }
        $s.TypeParagraph(); $s.TypeText("Nota de $name"); $s.TypeParagraph(); $s.TypeParagraph()
        $at = { param($n) $r = $d.Paragraphs($n).Range; [void]$r.MoveEnd(1, -1); $r }
        $t = $d.Tables.Add((& $at 6), 1, 2); $t.Cell(1, 1).Range.Text = $name; $t.Cell(1, 2).Range.Text = 'celda'
        $r = & $at 5; $r.Collapse(0); $n = $d.Footnotes.Add($r); $n.Range.Text = "Al pie, $name"
        $c = $d.ContentControls.Add(1, (& $at 4)); $c.Range.Text = "Contrato de $name"; $c.Title = 'ligado'
        $c = $d.ContentControls.Add(1, (& $at 3)); $c.Range.Text = $name; $c.Title = 'libre'
        [void]$d.Fields.Add((& $at 2), -1, 'MERGEFIELD Ciudad', $false)
        $n = $d.Comments.Add($d.Paragraphs(1).Range); $n.Range.Text = "Comenta $name"
        $box = $d.Shapes.AddTextbox(1, 300, 300, 200, 60); $box.TextFrame.TextRange.Text = "Cuadro de $name"
        $d.Sections(1).Headers(1).Range.Text = "Cabecera de $name"
        $d.Sections(1).Footers(1).Range.Text = "Pie de $name"
        $d.TrackRevisions = $true
        $r = $d.Content; if ($r.Find.Execute('firmo')) { $r.Text = "$name firma" }
        $d.TrackRevisions = $false
        $d.SaveAs2("$Dir\word.docx", 16); $d.SaveAs2("$Dir\word.docm", 13); $d.SaveAs2("$Dir\word.dotx", 14); $d.Close([ref]0)
    }
    Use-Excel {
        param($app)
        $b = $app.Workbooks.Add(); $w = $b.Worksheets.Item(1); $w.Name = 'Precio'
        $w.Range('A1').Value2 = 'Precio'; $w.Range('B1').Value2 = 'Cantidad'; $w.Range('C1').Value2 = 'Suma'
        $w.Range('A2').Value2 = 2025; $w.Range('B2').Value2 = 3; $w.Range('A3').Value2 = 7; $w.Range('B3').Value2 = 1
        $l = $w.ListObjects.Add(1, $w.Range('A1:C3'), $null, 1); $l.Name = 'Ventas'
        $w.Range('C2').Formula = '=[@Cantidad]*2'
        $l.ShowTotals = $true; $w.Range('A4').Value2 = 'Total Precio'
        $w.Range('E1').Value2 = "Precio de $name"; $w.Range('E1').Characters(1, 13).Font.Bold = $true
        $w.Range('E2').Formula = '=E1&"!"'; $w.Range('E3').Value2 = 'Cantidad'; $w.Range('E4').Value2 = 'Precio 2025'
        [void]$w.Range('E5').AddComment("Precio seg${e} $name")
        $x = $w.Shapes.AddTextbox(1, 400, 100, 200, 60); $x.TextFrame2.TextRange.Text = "Cuadro: Precio"
        $art = $w.Shapes.AddSmartArt($app.SmartArtLayouts.Item(1)); $art.SmartArt.AllNodes.Item(1).TextFrame2.TextRange.Text = "Arte $name"
        $w.PageSetup.LeftHeader = '&"Arial,Bold"&12Precio'; $w.PageSetup.CenterFooter = 'Precio && &P'
        $chart = $w.ChartObjects().Add(400, 200, 200, 150); $chart.Chart.SetSourceData($w.Range('A1:B3'))
        $b.SaveAs("$Dir\book.xlsx", 51); $b.SaveAs("$Dir\book.xlsm", 52); $b.Close($false)
    }
    Use-PowerPoint {
        param($app)
        $p = $app.Presentations.Add(0)
        $s = $p.Slides.Add(1, 2)
        $s.Shapes.Item(1).TextFrame.TextRange.Text = "Hola $name"
        $s.Shapes.Item(1).TextFrame.TextRange.Characters(8, 3).Font.Bold = -1
        $s.Shapes.Item(2).TextFrame.TextRange.Text = "Uno`rDos $name"
        $t = $s.Shapes.AddTable(1, 2); $t.Table.Cell(1, 1).Shape.TextFrame.TextRange.Text = $name
        $s.NotesPage.Shapes.Placeholders.Item(2).TextFrame.TextRange.Text = "Nota de $name"
        $p.SaveAs("$Dir\deck.pptx", 24); $p.SaveAs("$Dir\deck.pptm", 25); $p.SaveAs("$Dir\deck.ppsx", 28); $p.Close()
    }
} else {
    $files = Get-ChildItem -LiteralPath $Dir -File
    Use-Word {
        param($app)
        foreach ($f in $files | Where-Object { $_.Name -match '\.do[ct][xm]$' }) {
            $k = $f.Name
            try { $d = $app.Documents.Open($f.FullName, $false, $true, $false, '', '', $false, '', '', 0, 0, $false, $false) }
            catch { Note $k 'DAMAGED'; continue }
            Note "$k body" $d.Content.Text
            $d.Revisions | ForEach-Object { Note "$k revision" $_.Range.Text }
            Note "$k header" $d.Sections(1).Headers(1).Range.Text
            Note "$k footer" $d.Sections(1).Footers(1).Range.Text
            if ($d.Footnotes.Count) { Note "$k footnote" $d.Footnotes.Item(1).Range.Text }
            if ($d.Comments.Count) { Note "$k comment" $d.Comments.Item(1).Range.Text }
            if ($d.Shapes.Count) { Note "$k box" $d.StoryRanges.Item(5).Text }
            Note "$k fields" $d.Fields.Count
            $d.ContentControls | ForEach-Object { Note ("$k control " + $_.Title) ($_.Range.Text + ' ' + $_.ShowingPlaceholderText) }
            $d.Close([ref]0)
        }
    }
    Use-Excel {
        param($app)
        foreach ($f in $files | Where-Object { $_.Name -match '\.xls[xm]$' }) {
            $k = $f.Name
            try { $b = $app.Workbooks.Open($f.FullName, 0, $true) } catch { Note $k 'DAMAGED'; continue }
            if ($b.Windows.Item(1).Caption -match '\[') { Note $k 'DAMAGED' }
            $w = $b.Worksheets.Item(1)
            foreach ($c in 'A1', 'B1', 'A2', 'C2', 'A4', 'E1', 'E2', 'E3', 'E4') { Note "$k $c" $w.Range($c).Text }
            if ($w.ListObjects.Count) {
                Note "$k columns" (($w.ListObjects.Item(1).ListColumns | ForEach-Object { $_.Name }) -join ',')
                Note "$k formula" $w.Range('C2').Formula
                Note "$k bold" $w.Range('E1').Characters(1, 1).Font.Bold
                Note "$k comment" $w.Range('E5').Comment.Text()
                Note "$k header" $w.PageSetup.LeftHeader
                Note "$k footer" $w.PageSetup.CenterFooter
                Note "$k charts" $w.ChartObjects().Count
                $w.Shapes | Where-Object { $_.Type -eq 17 } | ForEach-Object { Note "$k box" $_.TextFrame2.TextRange.Text }
                $w.Shapes | Where-Object { $_.HasSmartArt } | ForEach-Object { Note "$k art" $_.SmartArt.AllNodes.Item(1).TextFrame2.TextRange.Text }
            }
            $b.Close($false)
        }
    }
    Use-PowerPoint {
        param($app)
        foreach ($f in $files | Where-Object { $_.Name -match '\.pp[ts][xm]$' }) {
            $k = $f.Name
            try { $p = $app.Presentations.Open($f.FullName, -1, 0, 0) } catch { Note $k 'DAMAGED'; continue }
            $i = 0
            foreach ($s in $p.Slides.Item(1).Shapes) {
                $i++
                if ($s.HasTable) { Note "$k table" $s.Table.Cell(1, 1).Shape.TextFrame.TextRange.Text }
                elseif ($s.HasTextFrame) { Note "$k shape$i" $s.TextFrame.TextRange.Text }
            }
            Note "$k notes" $p.Slides.Item(1).NotesPage.Shapes.Placeholders.Item(2).TextFrame.TextRange.Text
            $p.Close()
        }
    }
    [IO.File]::WriteAllLines("$Dir\log.txt", $log)
}
