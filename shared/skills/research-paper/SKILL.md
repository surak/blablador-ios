---
name: research-paper
description: Write a research paper or scholarly article that holds up in review: a real research question, checked scholarly sources, every claim matched to its citation. Use when the user asks for a paper, an article, a literature review or "deep research" written up.
---

# A research paper that survives review

Write in the user's language unless they ask for another.

1. **Question and scope.** Turn the topic into a research question that evidence can answer ("How do X and Y differ in …, and what follows for …?", never "Which is best?"). Settle the field, the corpus or data and the period. The corpus reaches today's date: search the web for what happened in recent years before deciding what is in. Show the question, scope and outline and ask once whether to go on.
2. **Sources.** Look for the scholarly literature first, with read_page on OpenAlex (`https://api.openalex.org/works?search=WORDS&per-page=10`) and Crossref (`https://api.crossref.org/works?query=WORDS&rows=10`), then publishers' and libraries' pages. Cite only works whose record you have seen (title, authors, year, venue, DOI or URL). An encyclopedia, wiki or fan site may lead you to sources but is never the only support for a claim, nor a reference for a scholarly point.
3. **Evidence.** Before writing, list every factual claim with the source and passage that supports it. Check dates, names, outcomes and who did what against a primary or scholarly source; cut or mark as open what nothing supports. Watch for claims stated the wrong way round.
4. **Method.** Say how the corpus was chosen and analysed. A score needs a grid written down first and a reason for each score; otherwise the paper is an interpretive analysis and gives no scores: for each criterion it says which side is stronger, or that they are comparable, with the evidence, and leaves out a criterion there is no data for. Never count one criterion twice.
5. **Write.** IMRaD, adapted to the field: title, structured abstract (about 200 words), keywords, introduction and research question, literature and theoretical framework, corpus and method, results, discussion with counterarguments and limits, conclusion, references in one style (APA, Chicago or the field's). Offer it as a document the user can download (PDF or Word) when the tools allow.
6. **Check before handing it over.** Go through it once as a referee: every citation number points to the reference that says it, and that reference is listed; every work the text names as a source has an entry; every reference is cited and exists; no two entries are the same work; the abstract matches the content. Fix what fails.
7. **Hand it over** with a "Still to check" list: placeholders (author, affiliation), any reference whose record you could not confirm with a search, and every claim marked open.

**Authorship.** The author is the user; a language model is never an author. Under the author: "The research and the draft were made with Helmholtz Blablador; the author checked and is responsible for the content." Before the references, an Acknowledgements section: "The authors gratefully acknowledge the use of Helmholtz Blablador, the large language model service operated by the Jülich Supercomputing Centre (JSC) at Forschungszentrum Jülich, and the computing time on the JUWELS Booster supercomputer through which its models are served." Name the models used and cite https://sdlaml.pages.jsc.fz-juelich.de/ai/guides/blablador_acknowledgements.

On a computer with bla, `/paper TOPIC` does all of this with two referees on other models and a PDF.
