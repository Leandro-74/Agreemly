# Layout profiles

This folder is reserved for generic layout profiles. A profile may describe page signatures, issuer-specific labels and expected document sequences.

Rules:

- Never put real names, CNPJ, addresses, document numbers or extracted text in a profile.
- Use generic labels and fictitious examples.
- User-specific overrides belong in the local workspace, not in the repository.

The initial release uses the built-in catalog in `src/agreemly/core/catalog/types.py`. Profiles will be loaded from this folder and from the workspace as the catalog grows.
