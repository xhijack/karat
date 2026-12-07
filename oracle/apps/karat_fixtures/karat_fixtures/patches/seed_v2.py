"""Fixture v2 untuk site yang sudah ada (bench migrate). Site baru diisi setup.after_install."""


def execute():
	from karat_fixtures.seed import seed_v2

	seed_v2()
