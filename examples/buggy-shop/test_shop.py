import shop


def test_total():
    assert shop.total([10, 20, 30]) == 60


def test_discount():
    assert shop.discount(200, 10) == 180


def test_average_empty():
    assert shop.average([]) == 0


def test_greet():
    assert shop.greet("ada lovelace") == "Hello, Ada Lovelace"
