import unittest
from dart_client import DartClient

class TestDartClient(unittest.TestCase):
    def test_client_initialization(self):
        client = DartClient(proxy_url="http://localhost:8080", session_id="test-session")
        self.assertEqual(client.proxy_url, "http://localhost:8080")
        self.assertEqual(client.session_id, "test-session")
        self.assertEqual(client.agent_version, "1.0.0")

if __name__ == "__main__":
    unittest.main()
