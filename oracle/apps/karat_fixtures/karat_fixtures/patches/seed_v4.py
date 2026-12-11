"""Fixture v4 untuk site yang sudah ada (bench migrate). Site baru diisi setup.after_install."""


def execute():
	from karat_fixtures.seed import seed_v4

	seed_v4()
