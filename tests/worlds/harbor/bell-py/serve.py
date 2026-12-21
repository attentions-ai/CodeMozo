import bell_pb2  # => import bell_pb2.py::
import bell_pb2_grpc  # => import bell_pb2_grpc.py::


class Bells(bell_pb2_grpc.BellServiceServicer):  # => inherits bell_pb2_grpc.py::BellServiceServicer
    def ListBells(self, request, context):  # => overrides bell_pb2_grpc.py::BellServiceServicer.ListBells; contract bell-proto:harbor/bell/v1/bell.proto::BellService.ListBells
        yield bell_pb2.Bell(bell_id="north")

    def TestBell(self, request, context):  # => overrides bell_pb2_grpc.py::BellServiceServicer.TestBell; contract bell-proto:harbor/bell/v1/bell.proto::BellService.TestBell
        return bell_pb2.RingReply(rung=True)

    # The contract has no rpc of this name.
    def Polish(self):
        return None


def serve(server):
    bell_pb2_grpc.add_BellServiceServicer_to_server(Bells(), server)  # => call bell_pb2_grpc.py::add_BellServiceServicer_to_server; call ::Bells
