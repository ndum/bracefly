# Neuerungen

## 0.11.1 (Vorschau)

### Bearbeiten

In Suchfeldern, Dialogen und allen anderen Eingabefeldern lässt sich Text jetzt mit der Maus
auswählen: durch Ziehen, ein Wort mit einem Doppelklick und die Zeile mit einem Dreifachklick.
Langer Text in einem Feld bleibt beim Klicken stehen. Ein Doppelklick auf den letzten
Buchstaben eines Wortes wählt nicht mehr das Leerzeichen dahinter aus.

Eine Datei, die keine Textdatei ist, zum Beispiel ein Archiv, lässt sich jetzt mit einer
Schaltfläche als Text öffnen. Sie ist dann schreibgeschützt.

## 0.11.0 (Vorschau)

### Bearbeiten

Die Pfeiltasten nach oben und unten gehen jetzt vom Rand einer Auswahl aus. Verschobene Zeilen
bleiben ausgewählt, und Enter zwischen JSX-Tags rückt immer ein. Text mit gemischten
Zeilenenden bringt den Editor nicht mehr zum Absturz.

### Speichern und lokaler Verlauf

Ändert ein anderes Programm eine Datei, während sie gespeichert wird, fragt Bracefly jetzt
nach, statt die Änderung zu überschreiben. Bricht das Speichern auf einem Netzlaufwerk ab,
wird der bisherige Inhalt wiederhergestellt. Eine beschädigte Sicherung von ungespeichertem
Text verhindert den Start nicht mehr.

### Terminal

Der Cursor bleibt in seiner Zeile, wenn sich die Fenstergröße ändert. Die Ausgabe eines
beendeten Programms lässt sich immer auswählen.

### Ausführen und Debuggen

Halten mehrere Prozesse an Haltepunkten an, zeigt Bracefly sie nacheinander. Endet der
Debugger unerwartet oder lehnt er einen Schritt ab, nennt eine Meldung den Grund. Wird ein
Programm beendet, endet unter Windows auch, was es im Hintergrund gestartet hat.

### Git

Der ausgewählte Branch bleibt ausgewählt, während die Liste aktualisiert wird. Wird ein Fetch,
Pull oder Push gestoppt, stört das einen Commit nicht mehr, der gleichzeitig in einem Terminal
geschrieben wird.

### Barrierefreiheit und Eingabemethoden

Unter Windows stürzt Bracefly nicht mehr ab, wenn sich ein Screenreader verbindet, während ein
Dialog geöffnet ist.

### Sicherheit

Ordner aus unbekannten Quellen lassen sich sicherer öffnen. Ein Repository kann Git nicht mehr
dazu bringen, vor der Zustimmung ein Programm auszuführen oder einen anderen Computer zu
kontaktieren. Verknüpfungen zu anderen Computern folgt Bracefly nur noch nach einer Rückfrage,
wo auch immer sie liegen. Mehrere Arten von Dateien, die den Editor zum Absturz brachten oder
einfroren, öffnen sich jetzt normal. Läuft Bracefly mit Administratorrechten, warten Updates
bis zum nächsten normalen Start.

### Installation und Updates

Bracefly unterstützt jetzt Windows 10 in der Version 22H2 (x64). Code erscheint dort in
Consolas, weil Cascadia Code erst zu Windows 11 gehört. Unter Windows 11 vor Version 24H2
blitzt beim Start kein schwarzes Fenster mehr auf.

Bracefly verwendet keine Pakete anderer Projekte mehr. Die Funktionen von Windows und macOS,
die es braucht, deklariert es jetzt selbst.

## 0.9.0 (Vorschau)

Die erste Version von Bracefly, für Windows 11 (x64) und macOS 27 (Apple Silicon).

### Ordner und Fenster

Jeder Ordner hat ein eigenes Fenster mit Dateibaum, Tabs und zwei Bereichen für den Text. Der
nächste Start stellt die Sitzung wieder her, und ungespeicherter Text übersteht einen Absturz.

### Bearbeiten

Mehrere Cursor, automatische Klammern und Anführungszeichen, Befehle für Zeilen und
Kommentare sowie eine Liste der Funktionen, Typen und Überschriften einer Datei.

### Vorschläge

Namen aus den Dateien des Ordners und aus der Standardbibliothek, mit Parametern und Typen.
Nach einem Punkt erscheinen die Felder und Methoden des Werts, in einem Aufruf die Parameter
der Funktion.

### Sprachen und Formatierung

Syntaxhervorhebung, auch für Typen und Funktionsaufrufe, und Einrückung für mehr als fünfzig
Sprachen und Formate. Weitere lassen sich in einer kleinen Datei beschreiben. Zum Formatieren
dient der Formatierer des Projekts oder des Computers.

### Suchen und Ersetzen

In einer Datei oder im ganzen Ordner, auch mit regulären Ausdrücken. Die Suche im Ordner
überspringt Dateien, die Git ignoriert.

### Speichern und lokaler Verlauf

Änderungen werden automatisch gespeichert, ohne die eines anderen Programms zu überschreiben.
Der lokale Verlauf bewahrt frühere Versionen einer Datei 30 Tage lang auf.

### Markdown-Vorschau

Neben dem Text oder an seiner Stelle, mit Tabellen, Aufgabenlisten, Bildern und
hervorgehobenem Code. Aus dem Netzwerk lädt die Vorschau nichts.

### Terminal

Die Shells des Computers unter dem Text, mit Tabs, Farbschemas, eigener Schriftart und den
Symbolen von Prompts wie Powerlevel10k.

### Ausführen und Debuggen

Eine Schaltfläche startet die aktuelle Datei oder ihr Projekt, zum Beispiel mit Cargo, Go,
.NET, Swift, Gradle, Maven, npm oder make. An einem Haltepunkt erscheinen die Aufrufliste und
die Werte der Variablen. Die Einstellungen zeigen die Programme für jede Sprache und helfen,
fehlende zu installieren.

### Git

Geänderte Dateien und Zeilen, Vergleich mit dem letzten Commit, Commits, Branches, Push,
Pull, Fetch und Klonen sowie der Verlauf einer Datei. Dafür wird das installierte Git
verwendet.

### GitHub und GitLab

Anmelden, eigene Repositories klonen und neue erstellen, auch für Organisationen und Gruppen.
Offene Pull und Merge Requests erscheinen mit Beschreibung, Prüfungen, Reviews und geänderten
Dateien. Auch eigene Server werden unterstützt.

### Einstellungen und Tastenkürzel

Helles und dunkles Farbschema, Oberfläche auf Deutsch und Englisch. Eine Suche findet
Einstellungen nach ihrem Namen, Tastenkürzel auch durch Drücken. Die Einstellungsdatei enthält
nur, was von den Standardwerten abweicht.

### Barrierefreiheit und Eingabemethoden

Alle Teile des Fensters unterstützen Screenreader unter Windows und macOS. Chinesisch,
Japanisch und Koreanisch lassen sich im Text, in Feldern und im Terminal eingeben.

### Installation und Updates

Installationsprogramme für Windows und macOS, ohne Administratorrechte. Veröffentlichte
Versionen laden Updates herunter, prüfen sie mit einem Schlüssel des Projekts und installieren
sie nach dem Schließen des Editors. Eine Seite über das Programm zeigt seine Version und die
Speicherorte seiner Dateien.
