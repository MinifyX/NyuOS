// Alle Rechte von Mello. Art: l lesen, h heikles Lesen, e harmlos, a ändern, g ändern nur mit Rückfrage, s senden und Ähnliches, x löschen und Ähnliches
// Stufen je Voreinstellung (Nur lesen, Mithelfen, Selbstständig): 0 Aus, 1 Fragt, 2 Erlaubt
const ART={l:[2,2,2],h:[1,1,2],e:[0,2,2],a:[0,1,2],g:[0,1,1],s:[0,1,1],x:[0,0,1]},HOECHSTENS={g:1,s:1,x:1};
const RECHTE=[
['Dateien','#2f8fe0','ordner','Ordner',[['Suchen und Namen sehen','l'],['Inhalt lesen','l'],['Anlegen und ändern','a'],['Verschieben und umbenennen','a'],['In den Papierkorb legen','x']]],
['Mail','#4f6bd8','mail','Konten',[['Mails lesen','l'],['Anhänge lesen','h'],['Entwürfe schreiben','e'],['Verschieben und markieren','a'],['Senden','s'],['Löschen','x']]],
['Kalender','#d9534f','kal','Konten',[['Termine lesen','l'],['Eintragen und ändern','a'],['Einladungen senden und beantworten','s'],['Löschen','x']]],
['Kontakte','#e58a2b','leute','Adressbücher',[['Namen und Adressen lesen','l'],['Notizen lesen','h'],['Anlegen und ändern','g'],['Löschen','x']]],
['Nachrichten','#1f9d76','ki','Chats',[['Freigegebene Chats lesen','l'],['Antworten entwerfen','e'],['Senden','s'],['Löschen','x']]],
['Fotos','#e8628f','image','Alben und Quellen',[['Suchen','l'],['Bilder ansehen','h']]],
['Musik','#8a5ce6','note','Dienste',[['Sehen, was läuft','l'],['Abspielen und steuern','e'],['Hörverlauf lesen','h'],['Wiedergabelisten ändern','a']]],
['Zuhause','#1597a5','home','Räume und Geräte',[['Geräte und Zustände sehen','l'],['Licht, Heizung, Medien schalten','e'],['Schlösser, Tore und Alarm','s']]],
['Programme','#86858e','prog','Programme',[['Öffnen','l'],['Schließen','a'],['Installieren und entfernen','x'],['Maus und Tastatur steuern','x']]],
['System','#1b1a1f','regler','Bereiche',[['Systeminfos sehen','l'],['Einstellungen ansehen','l'],['Einstellungen ändern','a']]],
['Internet','#3f7fbf','welt','Webseiten',[['Im Web suchen','l'],['Webseiten lesen','l'],['Dateien herunterladen','g'],['Nach privaten Inhalten ins Web','s']]],
['Bildschirm','#5f5d66','pc','Programme',[['Markiertes erklären','l'],['Bildausschnitt ansehen','h'],['Zwischenablage lesen','h']]]];
if(typeof module!='undefined')module.exports={ART,HOECHSTENS,RECHTE};
