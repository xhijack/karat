"""Fixture v3 untuk site yang sudah ada (bench migrate). Site baru diisi setup.after_install."""


def execute():
	from karat_fixtures.seed import seed_v3

	seed_v3()
