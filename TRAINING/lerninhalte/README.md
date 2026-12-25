# Lerninhalte und Quellen

Alles, was ein Training lernt, und alles, woraus es entsteht, liegt hier
an einem Ort: die Werke, die Werkzeuge, die aus einem Werk Material machen,
und die fertigen Trainingsmappen.

| Ort | Inhalt | im Repositorium |
|---|---|---|
| `material/` | die Buchkette: aus einem Buch wird Material ([README](material/README.md)) | ja |
| `material/quellen/` | die Werke, aus denen Mappen entstehen (Bücher, Texte, eigene Unterlagen) | nein |
| `mappen/` | die Trainingsmappen: Lern- und Haltezeilen, Gespräche, Lernziel, Steckbrief | nein |

⚑ **Werke und Mappen bleiben lokal.** Ein Werk gehört meist einem Dritten,
und eine Mappe enthält es in Teilen; beides wandert darum nie ins
Repositorium. Versioniert sind nur die Werkzeuge und ihre Räder.

⚑ **Das Ausgangsmodell kommt aus dem Katalog.** Hier liegt nur, was gelernt
wird; woran es gelernt wird, steht unter `MODELS/llm` (Katalog) und
`INTEGER_LLM/artifacts`. Ein trainiertes Modell bekommt dort seinen
Katalogeintrag, seine Gleitkommagewichte landen unter
`MODELS/weights/trained`.

📌 **Früher zwei Ordner nebeneinander.** Bis 2026-12-24 lagen `material/`
und `mappen/` direkt unter `TRAINING/`; Werk, Werkzeug und Ergebnis
gehören aber zusammen, und wer eine Mappe sucht, sucht sie neben ihrem
Werk.
