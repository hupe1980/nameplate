+++
title = "nameplate"
description = "Eichfristen für Strom-, Gas-, Wasser- und Wärmezähler nach MessEV § 34 und Anlage 7, mit Wortlaut jeder Vorschrift. Rechner, Register, API, MCP. Open Source."

[extra]
features = [
  "Eichfrist nach MessEV § 34 und Anlage 7, mit Wortlaut jeder Vorschrift",
  "Stichprobenplan nach GM-VA SPV mit spätestem sicheren Prüfbeginn",
  "Lose aus dem Register: Countdown zum Prüfbeginn, Losakte, Bescheid",
  "Register des Gerätebestands mit Stichtag und Kenntnisstand",
  "Pläne für den Zählerwechsel: Besuche je Monat, ein Besuch je Gebäude",
  "Aufträge an den Außendienst (TMF697), Rückmeldungen als Ausbau und Einbau im Register",
  "Abgleich mit dem ERP: CSV und SAP IS-U, Vorschau, Übernahme als Änderungssatz",
  "Befunde: vierzehn Prüfungen über dem Bestand und den Smart-Meter-Gateways, mit Vorschrift und erstem Schritt",
  "Betrieb der Smart-Meter-Gateways von imsys: Zertifikat, letzter Kontakt, gehörte Zähler",
  "Container-Image für amd64 und arm64, mit SBOM, Herkunftsnachweis und Sigstore-Signatur",
  "KI-Vorschläge, geprüft und gekennzeichnet: Frage als Abfrage, Typenschild vom Foto",
  "Regelwächter: jedes Zitat wöchentlich gegen den veröffentlichten Gesetzestext geprüft",
  "REST-API, MCP-Server, Webhooks und CloudEvents, Anmeldung über OAuth 2.0 (RFC 9068)",
]
faq = [
  { q = "Was ist die Eichfrist eines Zählers?", a = "Die Zeit, in der ein geeichtes Messgerät im geschäftlichen Verkehr verwendet werden darf. Ihre Länge steht in Anlage 7 der Mess- und Eichverordnung (MessEV), ihr Beginn und Ende in MessEV § 34. Danach muss das Gerät nachgeeicht, per Stichprobe verlängert oder getauscht werden." },
  { q = "Wie lange ist die Eichfrist eines Stromzählers?", a = "Ein elektronischer Elektrizitätszähler hat 8 Jahre (Anlage 7 Nr. 6.3), ein Ferraris-Zähler mit Induktionsmesswerk 16 Jahre (Nr. 6.1). Fristen ab einem Jahr enden erst mit dem Ende des Jahres, in dem sie rechnerisch ablaufen (MessEV § 34 Abs. 2 Satz 1): ein Zähler mit der Kennzeichnung M19 darf bis zum 31.12.2027 verwendet werden." },
  { q = "Wie lange ist die Eichfrist von Wasser-, Gas- und Wärmezählern?", a = "Kalt- und Warmwasserzähler 6 Jahre (Anlage 7 Nr. 5.5.1 und 5.5.2), Wärmezähler 6 Jahre (Nr. 7.1), Balgengaszähler bis 10 m³/h 8 Jahre (Nr. 5.6.2). Smart-Meter-Gateways und Messwandler sind nicht befristet." },
  { q = "Wann beginnt die Eichfrist?", a = "Mit der Eichung, mit dem Inverkehrbringen oder, wenn nur die Kennzeichnung bekannt ist, mit dem Jahr auf dem Typenschild: bei „M19“ wird vermutet, dass das Gerät 2019 in Verkehr gebracht wurde (MessEV § 34 Abs. 1 und Abs. 2 Satz 2). Nach einer rechtzeitigen Nacheichung beginnt die neue Frist mit dem Ablauf der alten (§ 34 Abs. 3)." },
  { q = "Was ist das Stichprobenverfahren?", a = "Ein Los gleichartiger Zähler kann seine Eichfrist verlängern, wenn eine Stichprobe die Prüfung besteht. Plan, Umfang und Annahmezahlen regelt die GM-VA SPV. nameplate rechnet aus, ob ein Los rettbar ist, mit welchem Plan, und bis wann die Prüfung spätestens beginnen muss, damit der Tausch noch gelingt, wenn sie scheitert. Die Lose stellt das Register selbst zusammen, mit Losakte für die Prüfstelle." },
  { q = "Wie groß darf der Bestand sein?", a = "Gemessen mit 1,1 Millionen Geräten auf einem Laptop: eine Geräteseite in 4 ms, die erste Seite aller Geräte in 29 ms, der Fristenhorizont in 145 ms. Alle Fristen nach einer Regeländerung neu herzuleiten dauert 29 Sekunden." },
  { q = "Wie plane ich den Zählerwechsel?", a = "Mit einem Plan: eine Abfrage wie frist:2027 sparte:gas und wie viele Besuche dein Team im Monat schafft. nameplate fasst alle Geräte eines Gebäudes, über alle Sparten, zu einem Besuch zusammen, verteilt die Besuche nach Fälligkeit auf Monate und zeigt jedes Gerät, das erst nach seiner Frist drankäme. Bei einem iMSys-Rollout hält es die dreimonatige Ankündigung nach MsbG § 37 Abs. 2 ein." },
  { q = "Wie kommen die Aufträge zum Außendienst?", a = "Beim Festschreiben wird jeder Besuch ein Auftrag im offenen Vertrag work-request@1 (TMF697): Gerät, Typenschild, Zeitfenster, was eingebaut werden soll. nameplate schickt ihn an dein Field-Service-System, oder zeigt ihn nur, solange du keinen Empfänger einstellst. Die Rückmeldung kommt signiert zurück; Ausbau, Zugang und Einbau des neuen Zählers stehen dann im Register, mit neuer Eichfrist. Was nicht passt, prüft ein Mensch." },
  { q = "Sehe ich, ob meine Smart-Meter-Gateways laufen?", a = "Ja, wenn dein Gateway-Administrator imsys nutzt oder seinen Vertrag spricht: imsys meldet jeden Zustand signiert, nameplate legt ihn neben das Register. Ein abgelaufenes TLS-Zertifikat (BSI TR-03109-4), ein Gateway ohne Kontakt seit 14 Tagen, ein Gateway, das das Register nicht kennt, und ein Zähler, den ein Gateway weit weg von seinem Einbauort hört, werden Befunde." },
  { q = "Gibt es nameplate als Container?", a = "Ja: ghcr.io/hupe1980/nameplate-nameplated für amd64 und arm64, distroless und ohne Root, mit SBOM, SLSA-Herkunftsnachweis und Sigstore-Signatur, die gh attestation verify prüft. Mit just demo läuft es neben dem Außendienst-System fieldlink." },
  { q = "Ersetzt nameplate die Eichbehörde?", a = "Nein. nameplate rechnet nach, was MessEG, MessEV und GM-VA SPV vorgeben, und zeigt jeden Schritt mit Wortlaut. Die Entscheidung trifft die Eichbehörde." },
  { q = "Werden meine Daten hochgeladen?", a = "Nein. Der Rechner läuft als WebAssembly im Browser und sendet nichts. Das Register betreibst du selbst, mit deiner eigenen PostgreSQL-Datenbank." },
  { q = "Was ist mit Zählern im Lager und Geräten ohne Eichpflicht?", a = "Die Eichfrist läuft auch im Lager weiter. Ist sie abgelaufen, meldet nameplate den Befund „Im Lager, Eichfrist abgelaufen“: vor dem Einbau nacheichen oder ausmustern. Steuerboxen, CLS-Modems und Rundsteuerempfänger erfasst du als nicht eichpflichtige Bauart; sie haben Platz, Gebäude und Pläne, aber keine Frist." },
  { q = "Was macht nameplate mit KI?", a = "Nur Vorschläge, und nur wenn du ein Modell einrichtest: eine Frage wird zur Abfrage, ein fremder ERP-Export bekommt ein Profil, eine Bauart ohne Grundlage eine Zeile der Anlage 7, ein Foto vom Typenschild wird Feld für Feld mit dem Register verglichen. nameplate prüft jeden Vorschlag, du übernimmst ihn; die Frist rechnet nie ein Modell. Wie gut ein Modell ist, misst nameplate an festen Eval-Sätzen. Ohne Modell fehlt nichts außer den Vorschlägen." },
  { q = "Kann ich das Register im Netz betreiben?", a = "Ja, mit Anmeldung über deinen Identity-Provider (Keycloak, Entra ID, Auth0 …): nameplate prüft Zugriffstokens nach RFC 9068, mit einem Scope zum Lesen und einem zum Schreiben. Ohne Anmeldung lauscht es nur auf der eigenen Maschine." },
  { q = "Kann ein KI-Assistent die Eichfristen abfragen?", a = "Ja. Das Register spricht das Model Context Protocol (MCP): ein Assistent kann Befunde, Geräte per Abfrage, Plätze, Pläne, Aufträge, Lose, Gateways und den Fristenhorizont lesen, mit derselben Herleitung wie der Schreibtisch. Schreiben kann er nicht." },
]
+++
