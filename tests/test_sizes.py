import pytest

from git_size_audit.sizes import format_size, git_size_arg, parse_size


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("0", 0),
        ("1024", 1024),
        ("512K", 512 * 1024),
        ("512k", 512 * 1024),
        ("512KB", 512 * 1024),
        ("512 KiB", 512 * 1024),
        ("1M", 1024 * 1024),
        ("1.5M", 1_572_864),
        ("2MiB", 2 * 1024 * 1024),
        ("2 MB", 2 * 1024 * 1024),
        ("1G", 1024**3),
        ("1.5GiB", int(1.5 * 1024**3)),
        ("2T", 2 * 1024**4),
        ("  10 M  ", 10 * 1024 * 1024),
        ("1b", 1),
        ("0.5K", 512),
    ],
)
def test_parse_size(text, expected):
    assert parse_size(text) == expected


@pytest.mark.parametrize("text", ["", "abc", "10XB", "-5M", "1.2.3M", "M", "10 M extra", "1,000"])
def test_parse_size_rejects_invalid(text):
    with pytest.raises(ValueError):
        parse_size(text)


@pytest.mark.parametrize(
    ("num_bytes", "expected"),
    [
        (0, "0 B"),
        (1, "1 B"),
        (512, "512 B"),
        (1023, "1023 B"),
        (1024, "1.0 KiB"),
        (1536, "1.5 KiB"),
        (1024 * 1024, "1.0 MiB"),
        (6_291_456, "6.0 MiB"),
        (13_828_987, "13.2 MiB"),
        (1024**3, "1.0 GiB"),
        (1024**4, "1.0 TiB"),
        (1024**5, "1.0 PiB"),
        (1024 * 1024 - 1, "1.0 MiB"),  # rounds up across the unit boundary instead of "1024.0 KiB"
    ],
)
def test_format_size(num_bytes, expected):
    assert format_size(num_bytes) == expected


def test_format_size_rejects_negative():
    with pytest.raises(ValueError):
        format_size(-1)


@pytest.mark.parametrize(
    ("num_bytes", "expected"),
    [
        (0, "0"),
        (1024, "1K"),
        (1024 * 1024, "1M"),
        (5 * 1024 * 1024, "5M"),
        (1024**3, "1G"),
        (2 * 1024**4, "2T"),
        (1_500_000, "1500000"),
    ],
)
def test_git_size_arg(num_bytes, expected):
    assert git_size_arg(num_bytes) == expected
