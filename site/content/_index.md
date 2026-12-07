+++
title = "nameplate"
description = "Eichfristen für Strom-, Gas-, Wasser- und Wärmezähler nach MessEV § 34 und Anlage 7, mit Herleitung: jedes Datum nennt seine Vorschrift und zitiert sie wörtlich. Rechner im Browser, Register für den ganzen Bestand, API, MCP und Webhooks. Open Source."

[extra]
faq = [
  { q = "Was ist die Eichfrist eines Zählers?", a = "Die Zeit, in der ein geeichtes Messgerät im geschäftlichen Verkehr verwendet werden darf. Ihre Länge steht in Anlage 7 der Mess- und Eichverordnung (MessEV), ihr Beginn und Ende in MessEV § 34. Danach muss das Gerät nachgeeicht, per Stichprobe verlängert oder getauscht werden." },
  { q = "Wie lange ist die Eichfrist eines Stromzählers?", a = "Ein elektronischer Elektrizitätszähler hat 8 Jahre (Anlage 7 Nr. 6.3), ein Ferraris-Zähler mit Induktionsmesswerk 16 Jahre (Nr. 6.1). Fristen ab einem Jahr enden erst mit dem Ende des Jahres, in dem sie rechnerisch ablaufen (MessEV § 34 Abs. 2 S. 1): ein Zähler mit der Kennzeichnung M19 darf bis zum 31.12.2027 verwendet werden." },
  { q = "Wie lange ist die Eichfrist von Wasser-, Gas- und Wärmezählern?", a = "Kalt- und Warmwasserzähler 6 Jahre (Anlage 7 Nr. 5.5.1 und 5.5.2), Wärmezähler 6 Jahre (Nr. 7.1), Balgengaszähler bis 10 m³/h 8 Jahre (Nr. 5.6.2). Smart-Meter-Gateways und Messwandler sind nicht befristet." },
  { q = "Wann beginnt die Eichfrist?", a = "Mit der Eichung, mit dem Inverkehrbringen oder, wenn nur die Kennzeichnung bekannt ist, mit dem Jahr auf dem Typenschild: bei „M19“ wird vermutet, dass das Gerät 2019 in Verkehr gebracht wurde (MessEV § 34 Abs. 1 und Abs. 2 S. 2). Nach einer rechtzeitigen Nacheichung beginnt die neue Frist mit dem Ablauf der alten (§ 34 Abs. 3)." },
  { q = "Was ist das Stichprobenverfahren?", a = "Ein Los gleichartiger Zähler kann seine Eichfrist verlängern, wenn eine Stichprobe die Prüfung besteht. Plan, Umfang und Annahmezahlen regelt die GM-VA SPV. nameplate rechnet aus, ob ein Los rettbar ist, mit welchem Plan, und bis wann die Prüfung spätestens beginnen muss, damit der Tausch noch gelingt, wenn sie scheitert." },
  { q = "Wie groß darf der Bestand sein?", a = "Gemessen mit 1,1 Millionen Geräten auf einem Laptop: eine Geräteseite in 2 ms, eine Seite der Fälligkeitsliste in unter 20 ms, der Fristenhorizont in 143 ms. Alle Fristen nach einer Regeländerung neu herzuleiten dauert 21 Sekunden." },
  { q = "Ersetzt nameplate die Eichbehörde?", a = "Nein. nameplate rechnet nach, was MessEG, MessEV und GM-VA SPV vorgeben, und zeigt jeden Schritt mit Wortlaut. Die Entscheidung trifft die Eichbehörde." },
  { q = "Werden meine Daten hochgeladen?", a = "Nein. Der Rechner läuft als WebAssembly im Browser und sendet nichts. Das Register betreibst du selbst, mit deiner eigenen PostgreSQL-Datenbank." },
  { q = "Kann ein KI-Assistent die Eichfristen abfragen?", a = "Ja. Das Register spricht das Model Context Protocol (MCP): ein Assistent kann Geräte, Plätze, die Fälligkeitsliste und den Fristenhorizont lesen, mit derselben Herleitung wie der Schreibtisch. Schreiben kann er nicht." },
]
+++
