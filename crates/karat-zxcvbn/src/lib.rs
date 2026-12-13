//! Port zxcvbn-python 4.5.0 (`zxcvbn/__init__.py:zxcvbn`, `matching.py`, `scoring.py`, `time_estimates.py`,
//! `feedback.py`; MIT) untuk kebijakan password Frappe (`frappe/utils/password_strength.py:test_password_strength`,
//! FR-AUTH-6, M5-D14).
//!
//! Kerangka M5 (S1, `docs/m5/plan.md` bagian 3.2): anggota workspace tanpa isi. Isi (matching, scoring, estimasi waktu,
//! feedback, data terbangkit) dikerjakan S6; signature publik `zxcvbn(password, user_inputs)` dikunci di
//! `docs/m5/interfaces.md`.
