---
name: arxiv
description: Search arXiv for papers on a topic, by an author or by id, and summarise them. Use when the user asks for papers, preprints, the literature, recent research or a summary of an arXiv paper.
---

# arXiv search and summaries

1. Search with read_page on arXiv's API (no key needed). Every word needs its field, joined with +AND+ (a bare + means OR):
   `https://export.arxiv.org/api/query?search_query=all:protein+AND+all:folding&start=0&max_results=10&sortBy=relevance`
   - For the newest instead: `sortBy=submittedDate&sortOrder=descending`.
   - Narrow with fields: `ti:` title, `au:` author (`au:Hinton`), `abs:` abstract, `cat:` category (`cat:cs.LG`), joined with `+AND+`, `+OR+`, `+ANDNOT+`; a phrase in `%22…%22`.
   - One paper by id: `https://export.arxiv.org/api/query?id_list=2401.12345`.
   - If the API answers nothing useful, try web_search with `site:arxiv.org`.
2. The answer lists entries: title, authors, published date, abstract (summary) and the id link `arxiv.org/abs/ID`. Never make up a paper, author, date or id: report only what came back.
3. For a short list, give each paper as: **title** (first author et al., year) — link — two or three plain sentences: what they did, how, and the main result. Group by theme when there are many, newest first when asked about recent work.
4. To summarise one paper in depth, read its full text: `https://arxiv.org/html/ID` (when that is missing, the PDF `https://arxiv.org/pdf/ID`). Summarise: the problem, the method, the key results with numbers, the limitations, and why it matters. Say which version you read.
5. End with the links, and offer to go deeper into one paper, to compare them or to search further.
