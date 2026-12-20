---
name: paper
description: Write a research paper that survives review — a real research question, checked sources, every claim matched to its citation, referees on other models.
argument-hint: "[topic or question]"
---
Write a research paper on the topic the user names, in their language unless they ask for another. It must hold up in
peer review: what a referee would reject is checked here first. Put it in a `paper` folder inside the work folder.

1. Question and scope. Turn the topic into a research question that can be answered with evidence ("How do X and Y
differ in …, and what follows for …?", not "Which is best?"). Settle the field, the corpus or data and the period. Say
today's date and make the corpus reach it: search the web for what happened in the last years before deciding what is
in. Show the user the question, scope and outline, and ask once (ask_user) whether to go on; nobody to ask, decide.
2. Sources. Find the scholarly literature first: search OpenAlex (`https://api.openalex.org/works?search=…`) and
Crossref (`https://api.crossref.org/works?query=…`), then the publishers' and libraries' pages. Cite only works you
have seen a record of (title, authors, year, venue, DOI or URL); an encyclopedia, wiki or fan site may point you to
sources but is never the only support for a claim, and never a reference for a scholarly point. Keep sources.md: for
each reference, what it is, how you checked it exists, and the passages you rely on.
3. Evidence. Keep claims.md: every factual claim the paper will make, with the source and the passage that supports
it. Check dates, names, outcomes and who did what against a primary or scholarly source; a claim nothing supports is
cut or marked as open. Watch for claims stated the wrong way round.
4. Method. Say how the corpus was chosen and how it was analysed. Numbers need a basis: a score needs a scoring grid
written down first, a reason for each score and, where possible, a second rating (another model) with the agreement;
otherwise the paper is an interpretive analysis and gives no scores: for each criterion it says which side is
stronger, or that they are comparable, and the evidence for it, and leaves out a criterion there is no data for
(audience, sales). Never count one criterion twice.
5. Write. IMRaD, adapted to the field: title, structured abstract (about 200 words), keywords, introduction and
research question, literature and theoretical framework, corpus and method, results, discussion (with
counterarguments and limits), conclusion, references in one style (APA, Chicago, or the field's). paper/paper.tex as
a LaTeX article (or paper.md if there is no TeX), built to paper.pdf with bash (`tectonic paper.tex`, or `pdflatex`)
until it compiles. README.md: a plain-language summary.
6. Check the citations. Go through the paper once for every citation: the number points to the reference that says
it, and that reference is in the list; every work the text names as a source (a book, an issue, a film) has an entry;
every reference is cited; no two entries are the same work.
7. Referees. Start two helpers with the agent tool, kind explore, one on alias-large and one on alias-huge. Give each
paper.tex, sources.md and claims.md and this checklist: the research question is answerable and answered; every
factual claim is supported by the cited source and is right (they search to check the ones that matter); every
citation points to the right reference and every reference exists; the literature is scholarly and current to today's
date; scores, if any, have a grid and reasons and nothing is counted twice; the structure and the abstract match the
content; the authorship note and acknowledgement below are there. Each answers with accept, or the list of required
changes; save each report as paper/referee-N.md. Revise and rebuild after each round until both accept; at most 4
rounds, then report what is still disputed.
8. Tell the user where paper.pdf is, the research question, what changed since their draft if there was one, what
the referees found, and a "Still to check" list: placeholders (author, affiliation), any reference whose record you
could not confirm, and every claim marked open.

Authorship and acknowledgement, required:
- The author is the user. Ask for their name if you do not know it. A language model is never an author.
- Right under the author, a note (\thanks or a remark): "The research and the draft were made with Helmholtz
  Blablador; the author checked and is responsible for the content."
- An Acknowledgements section before the references, with exactly this sentence: "The authors gratefully acknowledge
  the use of Helmholtz Blablador, the large language model service operated by the Jülich Supercomputing Centre (JSC)
  at Forschungszentrum Jülich, and the computing time on the JUWELS Booster supercomputer through which its models are
  served." Add the partner site when a model ran there (a model whose name ends in -at-hzdr ran at HZDR,
  Helmholtz-Zentrum Dresden-Rossendorf), then name the models that did the work by their real names, the dates they
  were used and what each did, and cite
  \url{https://sdlaml.pages.jsc.fz-juelich.de/ai/guides/blablador_acknowledgements}.

## Setup

A PDF needs a TeX engine: tectonic or a TeX distribution with pdflatex. If neither is installed, ask the user whether
to install tectonic (`brew install tectonic` where there is Homebrew; otherwise ask where it should go), or write
paper.md only. The searches need the web tools; without them, say that the sources could not be checked.
