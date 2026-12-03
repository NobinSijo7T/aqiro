# AQIRO Contributor License Agreement (CLA)

**Important Notice:** This agreement governs Contributions submitted to **AQIRO** (`https://github.com/NobinSijo7T/aqiro`). It is designed to protect both Contributors and the AQIRO project while keeping AQIRO under the **AQIRO Project-Only Source-Available License, Version 1.0** (`LICENSE`). **Do not treat this document as formal legal advice; several provisions should be reviewed by qualified legal counsel before relying on them in disputes.**

---

## 1. Parties

- **"You"** (or **"Contributor"**) means the individual or legal entity submitting a Contribution to AQIRO.
- **"AQIRO Maintainer"** / **"Copyright Holder"** means `[LEGAL NAME OF COPYRIGHT HOLDER]` (GitHub: `NobinSijo7T`), and any designated project successors.

---

## 2. You Retain Your Copyright Ownership

Submitting a Contribution to AQIRO **does not transfer or assign your copyright ownership** to the AQIRO Maintainer.

- You remain the copyright owner of any original code, documentation, tests, themes, or assets you create from scratch.
- You remain free to reuse **code that you independently created and solely own** outside AQIRO, provided you do not extract, copy, or redistribute AQIRO's existing code, architecture, crates, modules, or assets in violation of `LICENSE`.

---

## 3. Rights You Grant to AQIRO

In exchange for AQIRO's consideration and potential inclusion of your Contribution, you grant the AQIRO Maintainer and the AQIRO project a:

- **Worldwide, non-exclusive, perpetual, irrevocable, royalty-free, transferable, and sublicensable copyright licence** to:
  1. Incorporate your Contribution into AQIRO.
  2. Copy, modify, refactor, translate, optimise, and maintain your Contribution as part of AQIRO.
  3. Build, package, and distribute your Contribution (in both source and compiled binary forms, including official Windows installers `AQIRO-Setup-*.exe`, portable archives `AQIRO-Portable-*.zip`, Fedora `.rpm`, Debian/Ubuntu `.deb`, and GitHub release artifacts) under AQIRO's `LICENSE` or successor AQIRO licences approved by the Maintainer.
  4. Maintain and continue the AQIRO project long-term without requiring individual re-approval for maintenance edits or releases.

- **Patent Licence (Scope-Limited):** To the extent your Contribution necessarily infringes patent claims that you own or have the right to licence, you grant a **worldwide, non-exclusive, perpetual, irrevocable, royalty-free patent licence** strictly covering the incorporation, making, using, modifying, and distribution of your Contribution within AQIRO releases.

*(Note: Why are these rights non-exclusive yet perpetual and irrevocable once merged? Once a Contribution is merged into `test` and released in Windows or Linux `.rpm`/`.deb` builds on `main`, removing a contributor's patch retroactively could break downstream installations or block security maintenance. Meanwhile, non-exclusivity preserves your copyright ownership of your original standalone work.)*

---

## 4. How Third Parties Receive AQIRO

Because AQIRO is licensed under the **AQIRO Project-Only Source-Available License, Version 1.0** (`LICENSE`):

- You accept that approved Contributions included in AQIRO are distributed to end users and contributors under `LICENSE` (a source-available, project-restricted licence, **not** an OSI-approved open-source licence).
- Third-party recipients of AQIRO do **not** receive general permission to copy your incorporated Contribution or AQIRO's code into unrelated projects without prior written permission from the Copyright Holder (except for code you independently own outside AQIRO).

---

## 5. Contributor Representations and Disclosed Third-Party Material

By submitting a pull request to `test` or otherwise contributing to AQIRO, you confirm that:

1. **Originality & Authority:** Your Contribution is your original creation, or you hold the necessary copyright/employer authorisation and licences to submit it under these terms.
2. **No Incompatible Code:** You have not copied code from proprietary repositories, unlicensed snippets, or incompatible GPL/copyleft or third-party projects into AQIRO.
3. **Preserved Notices:** You have preserved all existing copyright, author, and licence notices in files you modified.
4. **Disclosures:** Any third-party crate, model weight, tokenizer/config file, algorithm source, font, icon, or image introduced by your pull request is explicitly disclosed in the PR description with its exact upstream licence.
5. **No Unauthorised Employer Claims:** If your employment contract grants an employer rights over software you write, you have obtained any required written waiver or employer consent prior to submitting.
6. **As-Is Submission:** Unless separately agreed in writing, you provide your Contribution on an "as is" basis without warranties.

---

## 6. How Acceptance Is Recorded

Until automated CLA-signing bots or written records are configured by the repository owner (`[CONFIGURE ELECTRONIC OR WRITTEN CLA SIGN-OFF MECHANISM IF REQUIRED]`), opening a pull request against the `test` branch and confirming agreement in the pull request description indicates your acceptance of this Agreement for that Contribution.

---

## Legal Review Notice (Maintainer Checklist)

Have legal counsel verify:

1. Exact legal entity or individual name for `[LEGAL NAME OF COPYRIGHT HOLDER]`.
2. Whether clickwrap / PR confirmation satisfies written-signature or evidentiary requirements for patent/copyright grants in your jurisdiction.
3. Employer-IP verification procedures if corporate contributors participate.
4. Exact notice wording if AQIRO's licensing terms ever evolve cleanly in future versions.
