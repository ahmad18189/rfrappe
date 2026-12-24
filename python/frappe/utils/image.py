"""frappe:frappe/utils/image.py: `strip_exif_data`, in Rust (`rust:file_doc`, BOT-03 batch 5d) with stock's
Pillow. `optimize_image` and `resize_images` are not built."""

import io  # noqa: F401
import os  # noqa: F401

from PIL import Image, ImageFile, ImageOps  # noqa: F401

from frappe import _core

ImageFile.LOAD_TRUNCATED_IMAGES = True  # image.py:10


def strip_exif_data(content, content_type) -> bytes:
	"""image.py:27-49."""
	return _core.image_strip_exif_data(content, content_type)


def __getattr__(name):
	if name.startswith("__"):
		raise AttributeError(name)
	raise NotImplementedError(f"frappe.utils.image.{name} is not implemented in RFrappe yet")
